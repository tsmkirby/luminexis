/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "common/imagebuf.h"
#include "common/interpolation.h"
#include "control/conf.h"
#include "develop/develop.h"
#include "develop/imageop_gui.h"
#include "develop/pixelpipe_hb.h"
#include "develop/tiling.h"
#include "gui/gtk.h"
#include <lensfun.h>
#include <xmmintrin.h>
#include <chrono>
#include <vector>

#include "lens_types.h"

extern "C" {
darktable_t darktable;
static const char *warp_preference;
void *dt_alloc_aligned(size_t size) { return _aligned_malloc(size, 64); }
void dt_free_align(void *memory) { _aligned_free(memory); }
void dt_print_ext(const char *message, ...) { (void)message; }
const char *dt_conf_get_string_const(const char *key)
{
  if(strcmp(key, "plugins/lighttable/export/pixel_interpolator_warp")) abort();
  return warp_preference;
}
gboolean dt_image_is_monochrome(const dt_image_t *img)
{
  return !!(img->flags & (DT_IMAGE_MONOCHROME | DT_IMAGE_MONOCHROME_BAYER));
}
void dt_iop_image_copy(float *out, const float *in, size_t count)
{
  memcpy(out, in, count * sizeof(float));
}
void dt_iop_copy_image_roi(float *out, const float *in, size_t channels,
                           const dt_iop_roi_t *roi_in, const dt_iop_roi_t *roi_out)
{
  if(roi_in->width == roi_out->width && roi_in->height == roi_out->height)
  {
    dt_iop_image_copy_by_size(out, in, roi_out->width, roi_out->height, channels);
    return;
  }
  for(int y = 0; y < roi_out->height; ++y)
    for(int x = 0; x < roi_out->width; ++x)
    {
      const int ix = roi_out->x + x - roi_in->x;
      const int iy = roi_out->y + y - roi_in->y;
      const bool inside = ix >= 0 && iy >= 0 && ix < roi_in->width && iy < roi_in->height;
      for(size_t c = 0; c < channels; ++c)
        *out++ = inside ? in[(iy * roi_in->width + ix) * channels + c] : 0.0f;
    }
}
size_t dt_strlcpy_to_fixed(char *destination, const char *source, size_t size)
{
  const size_t length = g_strlcpy(destination, source, size);
  const size_t used = strlen(destination) + 1;
  memset(destination + used, 0, size - used);
  return length;
}
}

template<typename T>
static void read(FILE *file, T &value)
{
  if(fread(&value, sizeof value, 1, file) != 1) abort();
}

template<typename T>
static void write(FILE *file, const T &value)
{
  if(fwrite(&value, sizeof value, 1, file) != 1) abort();
}

static void lens_case(FILE *input, FILE *output, lfDatabase &db)
{
  dt_iop_lens_params_t params = {};
  int mono, mask, interpolator, channels;
  int width, height;
  dt_iop_roi_t in_roi, out_roi;
  read(input, params);
  read(input, mono);
  read(input, mask);
  read(input, interpolator);
  read(input, channels);
  read(input, width);
  read(input, height);
  read(input, in_roi);
  read(input, out_roi);

  const char *preferences[] = { "bilinear", "bicubic", "lanczos2", "lanczos3" };
  warp_preference = preferences[interpolator];
  dt_iop_module_t module = {};
  dt_develop_t dev = {};
  dt_dev_pixelpipe_t pipe = {};
  dt_dev_pixelpipe_iop_t piece = {};
  dt_iop_lens_global_data_t global = {};
  dt_iop_lens_gui_data_t gui = {};
  global.db = &db;
  module.global_data = &global;
  module.dev = &dev;
  piece.pipe = &pipe;
  piece.colors = channels;
  piece.buf_in.width = width;
  piece.buf_in.height = height;
  pipe.mask_display = static_cast<dt_dev_pixelpipe_display_mask_t>(mask & 0xffff);
  if(mono) dev.image_storage.flags = DT_IMAGE_MONOCHROME;
  if(params.method == DT_IOP_LENS_METHOD_EMBEDDED_METADATA)
  {
    read(input, dev.image_storage.exif_correction_type);
    read(input, dev.image_storage.exif_correction_data);
    dev.image_storage.p_width = width;
    dev.image_storage.p_height = height;
  }
  dev.image_storage.width = width;
  dev.image_storage.height = height;
  dev.gui_attached = TRUE;
  module.gui_data = &gui;
  pipe.type = static_cast<dt_dev_pixelpipe_type_t>(
    DT_DEV_PIXELPIPE_PREVIEW | ((mask & 0x10000) ? DT_DEV_PIXELPIPE_FULL : 0));
  gui.vig_masking = !!(mask & 0x20000);
  dt_pthread_mutex_init(&module.gui_lock, nullptr);
  init_pipe(&module, &pipe, &piece);
  commit_params(&module, &params, &pipe, &piece);
  write(output, gui.corrections_done);
  if(params.method == DT_IOP_LENS_METHOD_EMBEDDED_METADATA)
  {
    const auto *data = static_cast<dt_iop_lens_data_t *>(piece.data);
    write(output, data->nc);
    fwrite(data->knots_dist, sizeof(float), data->nc, output);
    fwrite(data->knots_vig, sizeof(float), data->nc, output);
    for(const auto &plane : data->cor_rgb)
      fwrite(plane, sizeof(float), data->nc, output);
    fwrite(data->vig, sizeof(float), data->nc, output);
  }
  dt_develop_tiling_t tiling = {};
  tiling_callback(&module, &piece, &in_roi, &out_roi, &tiling);
  write(output, tiling.factor);
  write(output, tiling.maxbuf);
  write(output, tiling.overlap);
  write(output, tiling.align);
  dt_iop_roi_t required;
  modify_roi_in(&module, &piece, &out_roi, &required);
  write(output, required);

  constexpr size_t points = 4;
  float forward[2 * points] = {0, 0, 3.25f, 8.5f, 12.5f, 9.25f, 63.75f, 39.5f};
  float backward[2 * points];
  memcpy(backward, forward, sizeof backward);
  write(output, distort_transform(&module, &piece, forward, points));
  write(output, forward);
  write(output, distort_backtransform(&module, &piece, backward, points));
  write(output, backward);

  const size_t in_pixels = size_t(in_roi.width) * in_roi.height;
  const size_t out_pixels = size_t(out_roi.width) * out_roi.height;
  const size_t in_count = in_pixels * channels;
  const size_t out_count = out_pixels * channels;
  // Allow the source's correction/color-only copy to write the full input extent.
  const size_t capacity = in_count > out_count ? in_count : out_count;
  float *in = static_cast<float *>(dt_alloc_aligned(in_count * sizeof(float)));
  float *out = static_cast<float *>(dt_alloc_aligned(capacity * sizeof(float)));
  float *mask_in = static_cast<float *>(dt_alloc_aligned(in_pixels * sizeof(float)));
  float *mask_out = static_cast<float *>(dt_alloc_aligned(out_pixels * sizeof(float)));
  if(fread(in, sizeof(float), in_count, input) != in_count ||
     fread(mask_in, sizeof(float), in_pixels, input) != in_pixels) abort();
  for(size_t i = 0; i < capacity; ++i) out[i] = -99.0f;
  process(&module, &piece, in, out, &in_roi, &out_roi);
  distort_mask(&module, &piece, mask_in, mask_out, &in_roi, &out_roi);
  if(mask & 0x40000) write(output, pipe.mask_display);
  if(fwrite(out, sizeof(float), capacity, output) != capacity ||
     fwrite(mask_out, sizeof(float), out_pixels, output) != out_pixels) abort();
  dt_free_align(in);
  dt_free_align(out);
  dt_free_align(mask_in);
  dt_free_align(mask_out);
  cleanup_pipe(&module, &pipe, &piece);
  dt_pthread_mutex_destroy(&module.gui_lock);
}

static void defaults_case(FILE *input, FILE *output, lfDatabase &db)
{
  dt_iop_module_t module = {};
  dt_develop_t dev = {};
  dt_iop_lens_global_data_t global = {};
  dt_iop_lens_params_t defaults = {};
  global.db = &db;
  module.global_data = &global;
  module.dev = &dev;
  module.default_params = &defaults;
  auto &img = dev.image_storage;
  read(input, img.exif_maker);
  read(input, img.exif_model);
  read(input, img.exif_lens);
  read(input, img.exif_crop);
  read(input, img.exif_focal_length);
  read(input, img.exif_aperture);
  read(input, img.exif_focus_distance);
  read(input, img.p_width);
  read(input, img.p_height);
  int mono, direction;
  read(input, mono);
  read(input, direction);
  if(mono) img.flags = DT_IMAGE_MONOCHROME;
  defaults.inverse = static_cast<dt_iop_lens_mode_t>(direction);
  reload_defaults(&module);
  write(output, defaults.camera);
  write(output, defaults.lens);
  write(output, defaults.crop);
  write(output, defaults.scale);
  write(output, defaults.focal);
  write(output, defaults.aperture);
  write(output, defaults.distance);
  write(output, defaults.target_geom);
  write(output, defaults.modify_flags);
}

static void legacy_case(FILE *input, FILE *output)
{
  int version;
  unsigned char bytes[356];
  read(input, version);
  read(input, bytes);
  void *new_data = nullptr;
  int32_t size = 0;
  int new_version = 0;
  const int status = legacy_params(nullptr, bytes, version, &new_data, &size, &new_version);
  write(output, status);
  write(output, size);
  write(output, new_version);
  if(new_data && fwrite(new_data, 1, size, output) != size_t(size)) abort();
  free(new_data);
}

static int benchmark(char **argv)
{
  lfDatabase db;
  if(!db.LoadDirectory(argv[1])) return 3;
  FILE *settings = fopen(argv[2], "rb");
  FILE *image = fopen(argv[3], "rb");
  if(!settings || !image) return 4;
  const int workers = atoi(argv[5]);
  const int runs = atoi(argv[6]);
  dt_iop_lens_params_t params;
  read(settings, params);
  int width, height, maximum;
  if(fscanf(image, "P6 %d %d %d", &width, &height, &maximum) != 3 ||
     fgetc(image) != '\n' || width <= 0 || height <= 0 || maximum != 65535)
    return 5;
  const size_t words = size_t(width) * height * 4;
  float *input = static_cast<float *>(dt_alloc_aligned(words * sizeof(float)));
  float *output = static_cast<float *>(dt_alloc_aligned(words * sizeof(float)));
  if(!input || !output) return 6;
  std::vector<unsigned char> row(size_t(width) * 6);
  for(int y = 0; y < height; ++y)
  {
    if(fread(row.data(), 1, row.size(), image) != row.size()) return 7;
    for(int x = 0; x < width; ++x)
    {
      float *pixel = input + 4 * (size_t(y) * width + x);
      for(int c = 0; c < 3; ++c)
      {
        const size_t offset = 6 * size_t(x) + 2 * c;
        pixel[c] = ((row[offset] << 8) | row[offset + 1]) / 65535.0f;
      }
      pixel[3] = 1.0f;
    }
  }
  dt_iop_module_t module = {};
  dt_develop_t dev = {};
  dt_dev_pixelpipe_t pipe = {};
  dt_dev_pixelpipe_iop_t piece = {};
  dt_iop_lens_global_data_t global = {};
  module.dev = &dev;
  module.global_data = &global;
  global.db = &db;
  piece.pipe = &pipe;
  piece.colors = 4;
  piece.buf_in.width = dev.image_storage.width = dev.image_storage.p_width = width;
  piece.buf_in.height = dev.image_storage.height = dev.image_storage.p_height = height;
  pipe.mask_display = DT_DEV_PIXELPIPE_DISPLAY_MASK;
  if(params.method == DT_IOP_LENS_METHOD_EMBEDDED_METADATA)
  {
    read(settings, dev.image_storage.exif_correction_type);
    read(settings, dev.image_storage.exif_correction_data);
  }
  fclose(settings);
  fclose(image);
  warp_preference = "bicubic";
  darktable.num_openmp_threads = workers;
  omp_set_num_threads(workers);
  _mm_setcsr(0x9f80);
  dt_pthread_mutex_init(&darktable.plugin_threadsafe, nullptr);
  init_pipe(&module, &pipe, &piece);
  commit_params(&module, &params, &pipe, &piece);
  const dt_iop_roi_t roi = {0, 0, width, height, 1.0f};
  for(int run = 0; run < runs; ++run)
  {
    const auto start = std::chrono::steady_clock::now();
    process(&module, &piece, input, output, &roi, &roi);
    const double elapsed = std::chrono::duration<double, std::milli>(
      std::chrono::steady_clock::now() - start).count();
    printf("darktable shipped %dx%d %d threads sample %d: %.3f ms\n",
           width, height, workers, run + 1, elapsed);
    fflush(stdout);
  }
  uint64_t sum = 0;
  for(size_t i = 0; i < words; ++i)
  {
    uint32_t bits;
    memcpy(&bits, &output[i], sizeof(bits));
    sum += bits;
  }
  printf("output sum %llu\n", static_cast<unsigned long long>(sum));
  cleanup_pipe(&module, &pipe, &piece);
  dt_pthread_mutex_destroy(&darktable.plugin_threadsafe);
  dt_free_align(input);
  dt_free_align(output);
  return 0;
}

int main(int argc, char **argv)
{
  if(argc == 7 && !strcmp(argv[4], "--bench")) return benchmark(argv);
  if(argc != 4 && (argc != 5 || (strcmp(argv[4], "--defaults") && strcmp(argv[4], "--legacy"))))
    return 2;
  static_assert(sizeof(dt_iop_lens_params_t) == 356);
  static_assert(sizeof(dt_iop_roi_t) == 20);
  lfDatabase db;
  if(!db.LoadDirectory(argv[1])) return 3;
  FILE *input = fopen(argv[2], "rb");
  FILE *output = fopen(argv[3], "wb");
  if(!input || !output) return 4;
  darktable.num_openmp_threads = 1;
  dt_pthread_mutex_init(&darktable.plugin_threadsafe, nullptr);
  omp_set_num_threads(1);
  _mm_setcsr(0x9f80);
  uint32_t cases;
  read(input, cases);
  for(uint32_t i = 0; i < cases; ++i)
  {
    if(argc == 5 && !strcmp(argv[4], "--legacy")) legacy_case(input, output);
    else if(argc == 5) defaults_case(input, output, db);
    else lens_case(input, output, db);
  }
  dt_pthread_mutex_destroy(&darktable.plugin_threadsafe);
  return fclose(input) || fclose(output);
}
