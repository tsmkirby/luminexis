/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "develop/blend.h"
#include "develop/imageop.h"
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void write_bytes(FILE *file, const void *data, size_t size)
{
  if(fwrite(data, 1, size, file) != size)
  {
    perror("capture write");
    exit(2);
  }
}

static uint32_t random_bits(void)
{
  static uint32_t seed = 0x82b173de;
  seed ^= seed << 13;
  seed ^= seed >> 17;
  seed ^= seed << 5;
  return seed;
}

static float sample(unsigned i)
{
  static const float edges[] = {
    -2.0f, -0.0f, 0.0f, 0x1p-22f, 0.125f, 0.49999997f, 0.5f, 0.50000006f,
    0.875f, 0.99999994f, 1.0f, 1.00000012f, 2.0f
  };
  return i < sizeof(edges) / sizeof(*edges)
    ? edges[i]
    : (float)(random_bits() >> 8) / 0x1p24f * 2.5f - 0.75f;
}

static void check_cl(int error)
{
  if(error)
  {
    fprintf(stderr, "OpenCL capture error %d\n", error);
    exit(5);
  }
}

static void report_speed(double samples[21], int width, int height, const char *label)
{
  for(int i = 1; i < 21; ++i)
    for(int j = i; j > 0 && samples[j] < samples[j - 1]; --j)
    {
      const double tmp = samples[j];
      samples[j] = samples[j - 1];
      samples[j - 1] = tmp;
    }
  printf("%dx%d mask + normal, %s median %.3f ms\n", width, height, label, samples[10]);
}

static void write_opencl_input(FILE *file, const float *a, const float *b, const float *form,
                                int width, int height, int iw, int ih, const int offsets[2], int lanes)
{
  const uint32_t dims[] = {width, height, iw, ih, offsets[0], offsets[1]};
  write_bytes(file, lanes == 4 ? "LXC4" : "LXC1", 4);
  write_bytes(file, dims, sizeof(dims));
  write_bytes(file, a, (size_t)iw * ih * lanes * sizeof(float));
  write_bytes(file, b, (size_t)width * height * lanes * sizeof(float));
  write_bytes(file, form, (size_t)width * height * sizeof(float));
}

static int capture_opencl(int argc, char **argv)
{
  const int batch = argc == 7 && !strcmp(argv[6], "bench-batch");
  const int bench = batch || (argc == 7 && !strcmp(argv[6], "bench"));
  const int lanes = argc == 7 && !strcmp(argv[6], "raw4") ? 4 : 1;
  const int bpp = sizeof(float) * lanes;
  char *dt_args[] = { argv[0], "--datadir", argv[3], "--configdir", argv[4],
                     "--cachedir", argv[5], "-d", "opencl", "--library", ":memory:", NULL };
  if(dt_init(11, dt_args, FALSE, FALSE, NULL)) return 4;
  const int dev = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
  if(dev < 0) return 5;
  dt_opencl_check_tuning(dev);
  const dt_blendop_cl_global_t *kernels = darktable.opencl->blendop;
  const int aligned = argc == 7 && !strcmp(argv[6], "raw1-aligned");
  const int width = bench ? 2048 : aligned ? 68 : 67, height = bench ? 1536 : 39;
  const int iw = width + 8, ih = height + 4, offsets[] = {4, 2};
  const size_t count = (size_t)width * height, input_count = (size_t)iw * ih;
  float *a = dt_alloc_align_float(input_count * lanes);
  float *b = dt_alloc_align_float(count * lanes);
  float *form = dt_alloc_align_float(count);
  float *result = dt_alloc_align_float(count * lanes);
  if(!a || !b || !form || !result) return 2;
  for(unsigned i = 0; i < input_count * lanes; ++i) a[i] = sample(i % 61);
  for(unsigned i = 0; i < count; ++i)
  {
    form[i] = i % 17 < 4 ? (float)(i % 17) / 3.0f : (float)(random_bits() >> 8) / 0x1p24f;
  }
  for(unsigned i = 0; i < count * lanes; ++i) b[i] = sample(i % 47);
  cl_mem src = dt_opencl_copy_host_to_image(dev, a, iw, ih, bpp);
  cl_mem processed = dt_opencl_copy_host_to_image(dev, b, width, height, bpp);
  cl_mem drawn = dt_opencl_copy_host_to_image(dev, form, width, height, 4);
  cl_mem weights = dt_opencl_alloc_device(dev, width, height, 4);
  cl_mem output = dt_opencl_alloc_device(dev, width, height, bpp);
  if(!src || !processed || !drawn || !weights || !output) return 5;
  const cl_mem unused = NULL;
  const int zero = 0, mode_mask = DEVELOP_MASK_MASK, mode_normal = DEVELOP_BLEND_NORMAL2;
  const float blend_param = 0.0f, opacity = 0.73759f;
  if(bench)
  {
    const int invert = DEVELOP_COMBINE_INV;
    double samples[21];
    for(int i = -5; i < 21; ++i)
    {
      const double start = dt_get_wtime();
      for(int dispatch = 0; dispatch < (batch ? 8 : 1); ++dispatch)
      {
        check_cl(dt_opencl_enqueue_kernel_2d_args(dev, kernels->kernel_blendop_mask_RAW, width, height,
          CLARG(src), CLARG(processed), CLARG(drawn), CLARG(weights), CLARG(width), CLARG(height),
          CLARG(opacity), CLARG(zero), CLARG(unused), CLARG(mode_mask), CLARG(invert), CLARG(offsets),
          CLARG(unused), CLARG(drawn), CLARG(zero)));
        check_cl(dt_opencl_enqueue_kernel_2d_args(dev, kernels->kernel_blendop_RAW, width, height,
          CLARG(src), CLARG(processed), CLARG(weights), CLARG(output), CLARG(width), CLARG(height),
          CLARG(mode_normal), CLARG(blend_param), CLARG(offsets), CLARG(zero)));
      }
      if(!dt_opencl_finish(dev)) return 5;
      if(i >= 0) samples[i] = (dt_get_wtime() - start) * 1000.0 / (batch ? 8 : 1);
    }
    report_speed(samples, width, height, batch ? "OpenCL resident batch per blend" : "OpenCL resident submit-to-finish");
    FILE *file = fopen(argv[2], "wb");
    if(!file) return 2;
    write_opencl_input(file, a, b, form, width, height, iw, ih, offsets, lanes);
    if(fclose(file)) return 2;

    float *cpu_weights = dt_alloc_align_float(count);
    if(!cpu_weights) return 2;
    const dt_iop_roi_t ri = { .width = iw, .height = ih, .scale = 1.0f };
    const dt_iop_roi_t ro = { .x = offsets[0], .y = offsets[1],
                              .width = width, .height = height, .scale = 1.0f };
    dt_develop_blend_params_t params = { .blend_mode = mode_normal, .mask_combine = invert,
                                        .opacity = 73.759f };
    dt_dev_pixelpipe_iop_t piece = { .blendop_data = &params, .colors = 1 };
    omp_set_dynamic(0);
    for(int workers = 1; workers <= 8; workers *= 8)
    {
      darktable.num_openmp_threads = workers;
      omp_set_num_threads(workers);
      for(int i = -5; i < 21; ++i)
      {
        memcpy(cpu_weights, form, count * sizeof(float));
        memcpy(result, b, count * sizeof(float));
        const double start = dt_get_wtime();
        dt_develop_blendif_raw_make_mask(&piece, a, result, &ri, &ro, cpu_weights);
        dt_develop_blendif_raw_blend(&piece, a, result, &ri, &ro, cpu_weights, 0);
        if(i >= 0) samples[i] = (dt_get_wtime() - start) * 1000.0;
      }
      report_speed(samples, width, height, workers == 1 ? "CPU one worker" : "CPU eight workers");
    }
    dt_free_align(cpu_weights);
  }
  else
  {
    FILE *file = fopen(argv[2], "wb");
    if(!file) return 2;
    write_opencl_input(file, a, b, form, width, height, iw, ih, offsets, lanes);
    for(int invert = 0; invert < 2; ++invert)
    {
      check_cl(dt_opencl_enqueue_kernel_2d_args(dev, kernels->kernel_blendop_mask_RAW, width, height,
        CLARG(src), CLARG(processed), CLARG(drawn), CLARG(weights), CLARG(width), CLARG(height),
        CLARG(opacity), CLARG(zero), CLARG(unused), CLARG(mode_mask), CLARG(invert), CLARG(offsets),
        CLARG(unused), CLARG(drawn), CLARG(zero)));
      check_cl(dt_opencl_copy_image_to_host(dev, result, weights, width, height, 4));
      write_bytes(file, result, count * sizeof(float));
    }
    for(unsigned mode = 0; mode <= 255; ++mode)
      for(unsigned reverse = 0; reverse < 2; ++reverse)
      {
        const unsigned flags = mode | (reverse ? DEVELOP_BLEND_REVERSE : 0);
        const int kernel = lanes == 4 ? kernels->kernel_blendop_RAW4 : kernels->kernel_blendop_RAW;
        check_cl(dt_opencl_enqueue_kernel_2d_args(dev, kernel, width, height,
          CLARG(src), CLARG(processed), CLARG(drawn), CLARG(output), CLARG(width), CLARG(height),
          CLARG(flags), CLARG(blend_param), CLARG(offsets), CLARG(zero)));
        check_cl(dt_opencl_copy_image_to_host(dev, result, output, width, height, bpp));
        write_bytes(file, result, count * bpp);
      }
    if(lanes == 1)
      for(int invert = 0; invert < 2; ++invert)
      {
        check_cl(dt_opencl_enqueue_kernel_2d_args(dev, kernels->kernel_blendop_mask_RAW, width, height,
          CLARG(src), CLARG(processed), CLARG(drawn), CLARG(weights), CLARG(width), CLARG(height),
          CLARG(opacity), CLARG(zero), CLARG(unused), CLARG(mode_mask), CLARG(invert), CLARG(offsets),
          CLARG(unused), CLARG(drawn), CLARG(zero)));
        for(unsigned reverse = 0; reverse < 2; ++reverse)
        {
          const unsigned flags = mode_normal | (reverse ? DEVELOP_BLEND_REVERSE : 0);
          check_cl(dt_opencl_enqueue_kernel_2d_args(dev, kernels->kernel_blendop_RAW, width, height,
            CLARG(src), CLARG(processed), CLARG(weights), CLARG(output), CLARG(width), CLARG(height),
            CLARG(flags), CLARG(blend_param), CLARG(offsets), CLARG(zero)));
          check_cl(dt_opencl_copy_image_to_host(dev, result, output, width, height, 4));
          write_bytes(file, result, count * sizeof(float));
        }
      }
    if(fclose(file)) return 2;
  }
  dt_opencl_release_mem_object(src);
  dt_opencl_release_mem_object(processed);
  dt_opencl_release_mem_object(drawn);
  dt_opencl_release_mem_object(weights);
  dt_opencl_release_mem_object(output);
  dt_free_align(a);
  dt_free_align(b);
  dt_free_align(form);
  dt_free_align(result);
  dt_opencl_unlock_device(dev);
  dt_cleanup();
  return 0;
}

int main(int argc, char **argv)
{
  if(argc == 6 || argc == 7) return capture_opencl(argc, argv);
  if(argc != 3) return 2;
  FILE *file = fopen(argv[2], "wb");
  if(!file) return 2;
  omp_set_dynamic(0);
  omp_set_num_threads(atoi(argv[1]));
  dt_develop_blend_params_t params = { 0 };
  dt_dev_pixelpipe_iop_t piece = { .blendop_data = &params, .colors = 1 };
  const uint32_t widths[] = { 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 31, 32, 33, 67, 256, 1, 2, 3, 4, 5 };
  const float endpoints[] = {-2.0f, -1.0f, -0x1p-149f, -0.0f, 0.0f, 0x1p-149f,
                              0.49999997f, 0.5f, 0.99999994f, 1.0f, 2.0f};
  const float opacities[] = {-0.0f, 0.0f, 0x1p-149f, 0.125f, 0.5f, 0.875f, 1.0f};
  const unsigned n_endpoint = sizeof(endpoints) / sizeof(*endpoints);
  const unsigned n_opacity = sizeof(opacities) / sizeof(*opacities);
  uint32_t size_count = sizeof(widths) / sizeof(*widths);
  write_bytes(file, "LXB1", 4);
  write_bytes(file, &size_count, sizeof(size_count));
  for(unsigned shape = 0; shape < size_count; ++shape)
  {
    const uint32_t width = widths[shape];
    const int endpoint_grid = shape >= size_count - 5;
    const uint32_t height = endpoint_grid ? n_endpoint * n_endpoint * n_opacity
                                         : width == 256 ? 68 : 7;
    const uint32_t x = 4, y = 2, iw = (width + x + 7) & ~3u, ih = height + y + 2;
    const size_t input_count = (size_t)iw * ih, count = (size_t)width * height;
    const dt_iop_roi_t ri = { .x = -5, .y = 8, .width = iw, .height = ih, .scale = 0.5f };
    const dt_iop_roi_t ro = { .x = ri.x + x, .y = ri.y + y, .width = width, .height = height, .scale = ri.scale };
    float *a = dt_alloc_align_float(input_count);
    float *b = dt_alloc_align_float(count);
    float *form = dt_alloc_align_float(count);
    float *mask = dt_alloc_align_float(count);
    float *out = dt_alloc_align_float(count);
    if(!a || !b || !form || !mask || !out) return 2;
    for(unsigned i = 0; i < input_count; ++i) a[i] = sample(i % 61);
    for(unsigned i = 0; i < count; ++i)
    {
      b[i] = sample(i % 47);
      form[i] = i % 17 < 4 ? (float)(i % 17) / 3.0f : (float)(random_bits() >> 8) / 0x1p24f;
    }
    if(endpoint_grid)
      for(unsigned row = 0; row < height; ++row)
        for(unsigned col = 0; col < width; ++col)
        {
          a[(row + y) * iw + x + col] = endpoints[row % n_endpoint];
          b[row * width + col] = endpoints[(row / n_endpoint) % n_endpoint];
          form[row * width + col] = opacities[row / (n_endpoint * n_endpoint)];
        }
    const uint32_t dimensions[] = { width, height, x, y, iw, ih };
    write_bytes(file, dimensions, sizeof(dimensions));
    write_bytes(file, a, input_count * sizeof(float));
    write_bytes(file, b, count * sizeof(float));
    write_bytes(file, form, count * sizeof(float));

    const float percents[] = { -3.0f, -0.0f, 0.0f, 11.123f, 50.0f, 73.759f, 100.0f, 120.0f };
    for(unsigned p = 0; p < sizeof(percents) / sizeof(*percents); ++p)
    {
      params.opacity = percents[p];
      for(unsigned inv = 0; inv < 2; ++inv)
      {
        params.mask_combine = inv ? DEVELOP_COMBINE_INV : 0;
        memcpy(mask, form, count * sizeof(float));
        dt_develop_blendif_raw_make_mask(&piece, a, b, &ri, &ro, mask);
        write_bytes(file, mask, count * sizeof(float));
      }
    }

    for(unsigned mode = 0; mode <= 255; ++mode)
      for(unsigned reverse = 0; reverse < 2; ++reverse)
      {
        params.blend_mode = mode | (reverse ? DEVELOP_BLEND_REVERSE : 0);
        memcpy(out, b, count * sizeof(float));
        dt_develop_blendif_raw_blend(&piece, a, out, &ri, &ro, form, 0);
        write_bytes(file, out, count * sizeof(float));
      }
    memcpy(out, b, count * sizeof(float));
    dt_develop_blendif_raw_blend(&piece, a, out, &ri, &ro, form, DT_DEV_PIXELPIPE_DISPLAY_ANY);
    write_bytes(file, out, count * sizeof(float));

    dt_free_align(a);
    dt_free_align(b);
    dt_free_align(form);
    dt_free_align(mask);
    dt_free_align(out);
  }
  if(fclose(file)) return 2;
  return 0;
}
