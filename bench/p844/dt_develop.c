/* SPDX-License-Identifier: GPL-3.0-or-later */
#include <glib/gstdio.h>
#include <tiffio.h>
#include <lcms2.h>
#include <inttypes.h>
#include "common/darktable.h"
#include "common/colorspaces.h"
#include "common/film.h"
#include "common/history.h"
#include "common/image.h"
#include "common/mipmap_cache.h"
#include "common/opencl.h"
#include "control/conf.h"
#include "develop/develop.h"
#include "develop/imageop.h"
#include "develop/pixelpipe_hb.h"
#include "imageio/imageio_module.h"

#ifdef P844_FLOAT_TERMINAL
static const char *p844_trace_dir;
static int p844_trace_step;

void p844_capture_stage(const char *op, const dt_iop_roi_t *roi, const dt_iop_buffer_dsc_t *format,
                       const void *host, void *device, int devid)
{
  if(!p844_trace_dir || format->datatype != TYPE_FLOAT ||
     (format->channels != 1 && format->channels != 4)) return;
  static const char *const selected[] = {
    "rawprepare", "temperature", "highlights", "demosaic", "exposure", "colorin",
    "channelmixerrgb", "colorbalancergb", "sigmoid", "colorout"
  };
  gboolean capture = FALSE;
  for(size_t i = 0; i < G_N_ELEMENTS(selected); i++)
    if(!strcmp(op, selected[i])) capture = TRUE;
  if(!capture) return;
  const size_t bpp = format->channels * sizeof(float);
  const size_t bytes = (size_t)roi->width * roi->height * bpp;
  void *readback = NULL;
  if(device)
  {
    readback = g_malloc(bytes);
    if(dt_opencl_copy_image_to_host(devid, readback, device, roi->width, roi->height, bpp) != CL_SUCCESS)
    {
      g_free(readback);
      return;
    }
    host = readback;
  }
  char *path = g_strdup_printf("%s/dt-%d-%s.f32", p844_trace_dir, p844_trace_step, op);
  if(host && g_file_set_contents(path, host, bytes, NULL))
    printf("P844_TAP\t%d\t%s\t%d,%d,%d,%d,%d\n", p844_trace_step, op,
           roi->x, roi->y, roi->width, roi->height, format->channels);
  g_free(path);
  g_free(readback);
}
#endif

static gboolean copy_hex(void *target, size_t size, const char *hex)
{
  if(strlen(hex) != size * 2) return FALSE;
  for(size_t i = 0; i < size; i++)
  {
    const int high = g_ascii_xdigit_value(hex[2 * i]);
    const int low = g_ascii_xdigit_value(hex[2 * i + 1]);
    if(high < 0 || low < 0) return FALSE;
    ((unsigned char *)target)[i] = high * 16 + low;
  }
  return TRUE;
}

static gboolean change_one(dt_develop_t *dev, dt_dev_pixelpipe_t *pipe,
                           const char *op, const char *hex)
{
  dt_dev_pixelpipe_iop_t *piece = NULL;
  for(GList *item = pipe->nodes; item; item = item->next)
  {
    dt_dev_pixelpipe_iop_t *candidate = item->data;
    if(candidate->module->multi_priority == 0 && !strcmp(candidate->module->op, op))
    {
      piece = candidate;
      break;
    }
  }
  const char *probe = g_getenv("P859_CPU_MODULE");
  const gboolean spatial_probe = probe && !strcmp(probe, op)
      && (!strcmp(op, "colorequal") || !strcmp(op, "atrous")
          || !strcmp(op, "bilat") || !strcmp(op, "hazeremoval")
          || !strcmp(op, "sharpen") || !strcmp(op, "shadhi") || !strcmp(op, "agx")
          || !strcmp(op, "filmicrgb") || !strcmp(op, "basecurve") || !strcmp(op, "rgbcurve")
          || !strcmp(op, "toneequal"));
  if(!piece || (!piece->enabled && strcmp(op, "shadhi") && !spatial_probe))
  {
    fprintf(stderr, "P844 no eligible pipe item for %s at history cursor %d\n", op, dev->history_end);
    return FALSE;
  }
  dt_iop_module_t *module = piece->module;
  if(!copy_hex(module->params, module->params_size, hex))
  {
    fprintf(stderr, "P844 invalid parameter bytes for %s, expected %zu bytes\n",
            op, (size_t)module->params_size);
    return FALSE;
  }
  if(piece->blendop_data)
    memcpy(module->blend_params, piece->blendop_data, sizeof(*module->blend_params));
  /* Headless history update. The normal history API handles an undone tail
     and merges successive movement of the same control. */
  dt_dev_add_history_item_ext(dev, module, TRUE, TRUE);
  pipe->changed = DT_DEV_PIPE_TOP_CHANGED;
  dt_dev_pixelpipe_change(pipe, dev);
  return TRUE;
}

static void log_modules(dt_dev_pixelpipe_t *pipe, dt_develop_t *dev)
{
  const char *separator = "";
  for(GList *node = pipe->nodes; node; node = node->next)
  {
    const dt_dev_pixelpipe_iop_t *piece = node->data;
    if(!piece->enabled) continue;
    const dt_iop_module_t *module = piece->module;
    const dt_dev_history_item_t *item = dt_dev_get_history_item(dev, module->op);
    const void *params = item ? item->params : module->default_params;
    char *digest = g_compute_checksum_for_data(G_CHECKSUM_SHA256, params, module->params_size);
    printf("%s%s:%d:%s", separator, module->op, module->multi_priority, digest);
    g_free(digest);
    separator = ",";
  }
  putchar('\n');
}

#ifdef P844_FLOAT_TERMINAL
extern void *p844_float_buffer;
extern const char *p844_focus_operation;
#endif

static const float *terminal(dt_dev_pixelpipe_t *pipe, size_t bytes, gboolean full)
{
  for(int i = 0; i < pipe->cache.entries; i++)
  {
    if(pipe->cache.size[i] != bytes) continue;
    if(full ? pipe->cache.hash[i] != pipe->backbuf_hash : pipe->cache.data[i] != pipe->backbuf)
      continue;
    const dt_iop_buffer_dsc_t *dsc = &pipe->cache.dsc[i];
    if(dsc->datatype == TYPE_FLOAT && dsc->channels == 4)
      return pipe->cache.data[i];
  }
  return NULL;
}

static gboolean publish_tiff(const char *destination, const float *pixels, int width, int height)
{
  char *tmp = g_strconcat(destination, ".part", NULL);
  TIFF *tif = TIFFOpen(tmp, "w");
  if(!tif) { g_free(tmp); return FALSE; }
  TIFFSetField(tif, TIFFTAG_IMAGEWIDTH, width);
  TIFFSetField(tif, TIFFTAG_IMAGELENGTH, height);
  TIFFSetField(tif, TIFFTAG_SAMPLESPERPIXEL, 3);
  TIFFSetField(tif, TIFFTAG_BITSPERSAMPLE, 32);
  TIFFSetField(tif, TIFFTAG_SAMPLEFORMAT, SAMPLEFORMAT_IEEEFP);
  TIFFSetField(tif, TIFFTAG_PHOTOMETRIC, PHOTOMETRIC_RGB);
  TIFFSetField(tif, TIFFTAG_PLANARCONFIG, PLANARCONFIG_CONTIG);
  TIFFSetField(tif, TIFFTAG_COMPRESSION, COMPRESSION_NONE);
  TIFFSetField(tif, TIFFTAG_ROWSPERSTRIP, 1);
  float *row = g_new(float, 3 * (size_t)width);
  gboolean ok = TRUE;
  for(int y = 0; y < height && ok; y++)
  {
    for(int x = 0; x < width; x++) memcpy(row + x*3, pixels + ((size_t)y*width+x)*4, 3*sizeof(float));
    ok = TIFFWriteScanline(tif, row, y, 0) >= 0;
  }
  g_free(row);
  ok = TIFFFlush(tif) && ok;
  TIFFClose(tif);
  ok = ok && !g_rename(tmp, destination);
  if(!ok) g_unlink(tmp);
  g_free(tmp);
  return ok;
}

static cmsCIELab rec2020_lab(const float rgb[4])
{
  static const uint32_t matrix_bits[3][3] = {
    {0x3f2c68d8, 0x3e29a6d4, 0x3e000d09},
    {0x3e8ede67, 0x3f2ce390, 0x3d3ad3c1},
    {0xbafd52fa, 0x3cf59ba4, 0x3f4bfe72}
  };
  float matrix[3][3];
  memcpy(matrix, matrix_bits, sizeof(matrix));
  double xyz[3] = {0.0};
  for(int channel = 0; channel < 3; channel++)
    for(int component = 0; component < 3; component++)
      xyz[channel] += (double)matrix[channel][component] * rgb[component];
  const cmsCIEXYZ input = {xyz[0], xyz[1], xyz[2]};
  cmsCIELab lab;
  cmsXYZ2Lab(cmsD50_XYZ(), &lab, &input);
  return lab;
}

static int compare_perceptual(const char *left, const char *right, const char *count, uint64_t width)
{
  char *end;
  const uint64_t pixels = g_ascii_strtoull(count, &end, 10);
  if(!pixels || *end || (width && pixels % width)) return 21;
  FILE *a = g_fopen(left, "rb");
  FILE *b = g_fopen(right, "rb");
  if(!a || !b) return 21;
#ifdef P859_PARALLEL_COMPARE
  static float lhs[65536][4], rhs[65536][4];
#else
  float lhs[1024][4], rhs[1024][4];
#endif
  double max_distance = 0.0, max_linear = 0.0;
  uint64_t rejected = 0, linear_pixels = 0, depth = 0, linear_depth = 0;
  for(uint64_t offset = 0; offset < pixels;)
  {
    const size_t batch = MIN(G_N_ELEMENTS(lhs), pixels - offset);
    if(fread(lhs, sizeof(lhs[0]), batch, a) != batch ||
       fread(rhs, sizeof(rhs[0]), batch, b) != batch) return 21;
    int invalid = 0;
#ifdef P859_PARALLEL_COMPARE
    #pragma omp parallel for reduction(max: max_distance, max_linear, depth, linear_depth) \
        reduction(+: rejected, linear_pixels) reduction(|: invalid)
#endif
    for(size_t i = 0; i < batch; i++)
    {
      double error = 0.0;
      for(int lane = 0; lane < 3; lane++)
      {
        if(!isfinite(lhs[i][lane]) || !isfinite(rhs[i][lane])) invalid = 1;
        error = MAX(error, fabs((double)lhs[i][lane] - rhs[i][lane]));
      }
      max_linear = MAX(max_linear, error);
      const uint64_t x = width ? (offset + i) % width : 0;
      const uint64_t y = width ? (offset + i) / width : 0;
      const uint64_t edge = width ? MIN(MIN(x, width - 1 - x), MIN(y, pixels / width - 1 - y)) : 0;
      if(error > 1e-5)
      {
        linear_pixels++;
        linear_depth = MAX(linear_depth, edge);
      }
      const cmsCIELab lab_a = rec2020_lab(lhs[i]);
      const cmsCIELab lab_b = rec2020_lab(rhs[i]);
      const double distance = cmsCIE2000DeltaE(&lab_a, &lab_b, 1.0, 1.0, 1.0);
      if(!isfinite(distance)) invalid = 1;
      max_distance = MAX(max_distance, distance);
      if(distance >= 0.5)
      {
        rejected++;
        depth = MAX(depth, edge);
      }
    }
    if(invalid) return 21;
    offset += batch;
  }
  if(fgetc(a) != EOF || fgetc(b) != EOF || ferror(a) || ferror(b)) return 21;
  fclose(a);
  fclose(b);
  printf("P844_DE2000 pixels=%" G_GUINT64_FORMAT " max=%.9g at_or_over_0.5=%" G_GUINT64_FORMAT "\n",
         pixels, max_distance, rejected);
  printf("P844_DISTANCE max_linear=%.9g linear_pixels=%" G_GUINT64_FORMAT
         " linear_depth=%" G_GUINT64_FORMAT " perceptual_depth=%" G_GUINT64_FORMAT "\n",
         max_linear, linear_pixels, linear_depth, depth);
  return rejected && linear_pixels ? 22 : 0;
}

/* Stream the already-rendered float TIFFs, retaining a row per engine. */
static int compare_perceptual_tiff(const char *left, const char *right, uint32_t width, uint32_t height)
{
  if(!width || !height) return 21;
  TIFF *files[] = {TIFFOpen(left, "r"), TIFFOpen(right, "r")};
  float *rows[2] = {NULL, NULL};
  double maximum = 0.0, squared = 0.0;
  uint64_t rejected = 0;
  int status = 21;
  for(int i = 0; i < 2; ++i)
  {
    uint32_t w, h;
    uint16_t bits, format, channels, planar, photometric;
    if(!files[i] || !TIFFGetField(files[i], TIFFTAG_IMAGEWIDTH, &w)
       || !TIFFGetField(files[i], TIFFTAG_IMAGELENGTH, &h) || w != width || h != height
       || !TIFFGetFieldDefaulted(files[i], TIFFTAG_BITSPERSAMPLE, &bits) || bits != 32
       || !TIFFGetFieldDefaulted(files[i], TIFFTAG_SAMPLEFORMAT, &format) || format != SAMPLEFORMAT_IEEEFP
       || !TIFFGetFieldDefaulted(files[i], TIFFTAG_SAMPLESPERPIXEL, &channels) || channels != 3
       || !TIFFGetFieldDefaulted(files[i], TIFFTAG_PLANARCONFIG, &planar) || planar != PLANARCONFIG_CONTIG
       || !TIFFGetField(files[i], TIFFTAG_PHOTOMETRIC, &photometric) || photometric != PHOTOMETRIC_RGB
       || TIFFScanlineSize(files[i]) != (tmsize_t)width * 3 * sizeof(float))
      goto done;
    rows[i] = g_new(float, (size_t)width * 3);
  }
  for(uint32_t y = 0; y < height; ++y)
  {
    if(TIFFReadScanline(files[0], rows[0], y, 0) < 0
       || TIFFReadScanline(files[1], rows[1], y, 0) < 0) goto done;
    int invalid = 0;
#ifdef P859_PARALLEL_COMPARE
    #pragma omp parallel for reduction(max:maximum) reduction(+:squared,rejected) reduction(|:invalid)
#endif
    for(uint32_t x = 0; x < width; ++x)
    {
      const size_t k = (size_t)x * 3;
      for(int c = 0; c < 3; ++c)
        if(!isfinite(rows[0][k+c]) || !isfinite(rows[1][k+c])) invalid = 1;
      const cmsCIELab a = rec2020_lab(rows[0] + k);
      const cmsCIELab b = rec2020_lab(rows[1] + k);
      const double distance = cmsCIE2000DeltaE(&a, &b, 1.0, 1.0, 1.0);
      if(!isfinite(distance)) invalid = 1;
      maximum = MAX(maximum, distance);
      squared += distance * distance;
      rejected += distance >= 0.5;
    }
    if(invalid) goto done;
  }
  printf("P873_TIFF_DE2000\t%.9g\t%.9g\t%" G_GUINT64_FORMAT "\n",
         maximum, sqrt(squared / ((double)width * height)), rejected);
  status = rejected ? 22 : 0;
done:
  for(int i = 0; i < 2; ++i)
  {
    g_free(rows[i]);
    if(files[i]) TIFFClose(files[i]);
  }
  return status;
}

#ifdef _WIN32
static LONG CALLBACK report_access_violation(EXCEPTION_POINTERS *exception)
{
  if(exception->ExceptionRecord->ExceptionCode == EXCEPTION_ACCESS_VIOLATION)
  {
    const void *address = exception->ExceptionRecord->ExceptionAddress;
    HMODULE module = NULL;
    char name[MAX_PATH] = {0};
    if(GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                          (LPCSTR)address, &module))
      GetModuleFileNameA(module, name, G_N_ELEMENTS(name));
    fprintf(stderr, "P844_EXCEPTION %s RVA=%" PRIxPTR " fault=%" PRIxPTR "\n", name,
            (uintptr_t)address - (uintptr_t)module, exception->ExceptionRecord->ExceptionInformation[1]);
    fflush(stderr);
  }
  return EXCEPTION_CONTINUE_SEARCH;
}
#endif

int main(int argc, char **argv)
{
  if((argc == 5 || argc == 6) && !strcmp(argv[1], "--compare-perceptual"))
    return compare_perceptual(argv[2], argv[3], argv[4], argc == 6 ? g_ascii_strtoull(argv[5], NULL, 10) : 0);
  if(argc == 6 && !strcmp(argv[1], "--compare-perceptual-tiff"))
    return compare_perceptual_tiff(argv[2], argv[3], g_ascii_strtoull(argv[4], NULL, 10),
                                   g_ascii_strtoull(argv[5], NULL, 10));
  if(argc != 10)
  {
    fprintf(stderr, "usage: p844-dt-develop RAW DATADIR MODULEDIR CONFIG CACHE FOLDER cpu|gpu METRIC MODE\n");
    return 2;
  }
  const gboolean gpu = !strcmp(argv[7], "gpu");
  const gboolean gpu_probe = g_getenv("P863_GPU_REPEATS") != NULL;
  const gboolean export_file = !strcmp(argv[8], "export-file");
  const gboolean full = strncmp(argv[8], "export-", 7) != 0;
  const gboolean sample = !strcmp(argv[9], "sample");
  const gboolean event_profile = gpu && sample && g_getenv("P859_EVENT_PROFILE");
  const gboolean unprofiled = g_getenv("P859_UNPROFILED") != NULL;
#ifdef P844_FLOAT_TERMINAL
  if(!sample && g_getenv("P844_STAGE_TRACE")) p844_trace_dir = argv[6];
  if(gpu && full)
  {
    if(!strcmp(argv[8], "exposure")) p844_focus_operation = "exposure";
    else if(!strcmp(argv[8], "contrast") || !strcmp(argv[8], "saturation"))
      p844_focus_operation = "colorbalancergb";
    else if(!strcmp(argv[8], "highlights")) p844_focus_operation = "shadhi";
  }
#endif
  char *args[30] = {
    argv[0], "--datadir", argv[2], "--moduledir", argv[3], "--configdir", argv[4],
    "--cachedir", argv[5], "--library", ":memory:", "--threads", "32",
    "--conf", "write_sidecar_files=never", "--conf", "resourcelevel=large",
    "--conf", gpu || gpu_probe ? "opencl=TRUE" : "opencl=FALSE", "--conf", "pixelpipe_cache=TRUE",
    "--conf", "plugins/lighttable/export/pixel_interpolator=lanczos3"
  };
  int n = g_strv_length(args);
  if(!gpu && !gpu_probe) args[n++] = "--disable-opencl";
  if(event_profile)
  {
    args[n++] = "-d";
    args[n++] = "perf";
    args[n++] = "-d";
    args[n++] = "opencl";
  }
  if(dt_init(n, args, FALSE, FALSE, NULL)) return 3;
#ifdef _WIN32
  AddVectoredExceptionHandler(1, report_access_violation);
#endif
  if((gpu || gpu_probe) && !dt_opencl_running()) { fprintf(stderr, "OpenCL unavailable\n"); return 4; }
  if(gpu_probe)
  {
    if(gpu) return 4;
    // Keep the reference pipe on CPU. The capture hook enables CL only
    // while it owns a device for the resident replay.
    dt_conf_set_bool("opencl", FALSE);
    darktable.opencl->enabled = FALSE;
  }
  darktable.color_profiles->display_type = DT_COLORSPACE_LIN_REC2020;
  darktable.color_profiles->display_intent = DT_INTENT_RELATIVE_COLORIMETRIC;
  int workers = 0;
  #pragma omp parallel
  {
    #pragma omp single
    workers = omp_get_num_threads();
  }
  if(workers != 32) return 4;
  dt_film_t film;
  char *parent = g_path_get_dirname(argv[1]);
  const dt_filmid_t filmid = dt_film_new(&film, parent);
  g_free(parent);
  const dt_imgid_t id = dt_image_import(filmid, argv[1], TRUE, FALSE);
  if(!dt_is_valid_imgid(id)) return 5;
  char *xmp = g_build_filename(argv[6], "base.xmp", NULL);
  const gboolean history_error = dt_history_load_and_apply(id, xmp, TRUE);
  g_free(xmp);
  if(history_error) return 6;
  dt_develop_t dev;
  dt_dev_init(&dev, FALSE);
  dt_dev_load_image(&dev, id);
  dt_mipmap_buffer_t raw;
  dt_mipmap_cache_get(&raw, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  if(!raw.buf || !raw.width || !raw.height || dev.image_storage.buf_dsc.datatype != TYPE_UINT16
     || dev.image_storage.buf_dsc.channels != 1) return 7;
  char *raw_digest = g_compute_checksum_for_data(G_CHECKSUM_SHA256, raw.buf,
                                                (size_t)raw.width * raw.height * sizeof(uint16_t));
  printf("P844_RAW\t%d\t%d\t%s\n", raw.width, raw.height, raw_digest);
  g_free(raw_digest);

  dt_dev_pixelpipe_t pipe = {0};
  gboolean ok = full ? dt_dev_pixelpipe_init(&pipe) :
      dt_dev_pixelpipe_init_export(&pipe, raw.width, raw.height, IMAGEIO_RGB | IMAGEIO_FLOAT, FALSE);
  if(!ok) return 8;
  dt_ioppr_resync_modules_order(&dev);
  dt_dev_pixelpipe_set_icc(&pipe, DT_COLORSPACE_LIN_REC2020, NULL, DT_INTENT_RELATIVE_COLORIMETRIC);
  dt_dev_pixelpipe_set_input(&pipe, &dev, (float *)raw.buf, raw.width, raw.height, raw.iscale);
  dt_dev_pixelpipe_create_nodes(&pipe, &dev);
  dt_dev_pixelpipe_synch_all(&pipe, &dev);
  dt_dev_pixelpipe_disable_after(&pipe, "colorout");
  dt_dev_pixelpipe_get_dimensions(&pipe, &dev, pipe.iwidth, pipe.iheight,
                                  &pipe.processed_width, &pipe.processed_height);

  char *script_path = g_build_filename(argv[6], "steps.txt", NULL);
  FILE *script = g_fopen(script_path, "r");
  g_free(script_path);
  if(!script) return 9;
  char op[64], hex[8192];
  unsigned scale_bits;
  int i = 0, x, y, w, h;
  const int device = gpu ? dt_opencl_lock_device(pipe.type) : DT_DEVICE_CPU;
  if(gpu && device <= DT_DEVICE_CPU) return 10;
  if(gpu) printf("P844_ADAPTER\t%s\n", darktable.opencl->dev[device].cname);
  /* The shipped CPU memory budget inspects all three Develop pipe pointers.
     Unused preview pipes carry zero cache usage in this headless run. */
  dt_dev_pixelpipe_t preview = {0}, secondary_preview = {0};
  dev.full.pipe = &pipe;
  dev.preview_pipe = &preview;
  dev.preview2.pipe = &secondary_preview;
  dt_develop_t *prior_dev = darktable.develop;
  darktable.develop = &dev;
  while(fscanf(script, "%d %d %d %d %x %63s %8191s", &x, &y, &w, &h, &scale_bits, op, hex) == 7)
  {
    float scale;
    memcpy(&scale, &scale_bits, sizeof(scale));
    if(!(scale > 0 && scale <= 1) || x < 0 || y < 0 || w <= 0 || h <= 0
       || x + w > (int)ceilf(pipe.processed_width * scale)
       || y + h > (int)ceilf(pipe.processed_height * scale)) { ok = FALSE; break; }
    if(strcmp(op, "-") && !change_one(&dev, &pipe, op, hex)) { ok = FALSE; break; }
    printf("P844_BEGIN\t%d\n", i);
    fprintf(stderr, "P844_BEGIN\t%d\n", i);
    fflush(stdout);
    darktable.unmuted = unprofiled ? 0 : DT_DEBUG_PIPE;
    if(sample && !unprofiled) darktable.unmuted |= DT_DEBUG_PERF;
    if(event_profile) darktable.unmuted |= DT_DEBUG_OPENCL;
    const uint64_t hits = pipe.cache.hits, tests = pipe.cache.tests;
    const size_t bytes = (size_t)w * h * 4 * sizeof(float);
    const int halo = full && scale == 1.0f && (x || y) ? 32 : 0;
    const int px = MAX(0, x - halo), py = MAX(0, y - halo);
    const int pw = halo ? MIN(pipe.processed_width, x + w + halo) - px : w;
    const int ph = halo ? MIN(pipe.processed_height, y + h + halo) - py : h;
    if(halo) printf("P844_CONTEXT\t%d\t%d,%d,%d,%d\n", i, px, py, pw, ph);
    const gint64 start = sample ? g_get_monotonic_time() : 0;
#ifdef P844_FLOAT_TERMINAL
    p844_float_buffer = NULL;
    p844_trace_step = i;
#endif
    const gboolean failed = dt_dev_pixelpipe_process(&pipe, &dev, px, py, pw, ph, scale, device);
    const gboolean synced = !gpu || dt_opencl_finish(device);
    darktable.unmuted = 0;
    const float *pixels = failed || !synced ? NULL :
#ifdef P844_FLOAT_TERMINAL
        p844_float_buffer;
#else
        terminal(&pipe, (size_t)pw * ph * 4 * sizeof(float), full);
#endif
    if(!pixels)
    {
      fprintf(stderr, "no verified RGBA f32 terminal cache buffer, ROI %d,%d,%d,%d\n", x,y,w,h);
      ok = FALSE;
      break;
    }
    float *crop = NULL;
    if(halo)
    {
      crop = g_malloc(bytes);
      const size_t stride = (size_t)w * 4;
      for(int row = 0; row < h; row++)
      {
        const size_t offset = ((size_t)(y - py + row) * pw + x - px) * 4;
        memcpy(crop + row * stride, pixels + offset, stride * sizeof(float));
      }
      pixels = crop;
    }
    const gint64 render_done = sample ? g_get_monotonic_time() : 0;
    char *name = g_strdup_printf("dt-%d.%s", i, export_file ? "tif" : "f32");
    char *destination = g_build_filename(argv[6], name, NULL);
    g_free(name);
    if(export_file) ok = publish_tiff(destination, pixels, w, h);
    const gint64 done = sample ? g_get_monotonic_time() : 0;
    if(!export_file && !g_getenv("P859_CPU_FIXTURE"))
      ok = g_file_set_contents(destination, (const char *)pixels, bytes, NULL);
    g_free(destination);
    g_free(crop);
    if(!ok) break;
    printf("P844_STEP\t%d\t%s\t%d\t%d,%d,%d,%d,%08x\t", i, gpu ? "gpu" : "cpu", workers, x,y,w,h,scale_bits);
    log_modules(&pipe, &dev);
    printf("P844_CACHE\t%d\t%" G_GUINT64_FORMAT "\t%" G_GUINT64_FORMAT "\n",
           i, pipe.cache.hits - hits, pipe.cache.tests - tests);
    printf("P844_BOUNDARY\t%s\t%s\n",
#ifdef P844_FLOAT_TERMINAL
           full ? "host-float-window" : "export-pipe",
#else
           full ? "full-screen-backcopy" : "export-pipe",
#endif
           gpu ? "readback-and-finish" : "host");
    if(sample) printf("P844_TIME\t%d\t%" G_GINT64_FORMAT "\n", i,
                      (export_file ? done - start : render_done - start) * 1000);
    i++;
  }
  if(!feof(script)) ok = FALSE;
  fclose(script);
  darktable.develop = prior_dev;
  dev.full.pipe = dev.preview_pipe = dev.preview2.pipe = NULL;
  if(gpu) dt_opencl_unlock_device(device);
  dt_dev_pixelpipe_cleanup(&pipe);
  dt_mipmap_cache_release(&raw);
  dt_dev_cleanup(&dev);
  dt_cleanup();
  return ok && i ? 0 : 11;
}

