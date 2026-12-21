/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/darktable.h"
#include "common/opencl.h"
#include "develop/imageop.h"
#include "develop/pixelpipe.h"
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PARAM_BYTES 416

typedef void (*init_pipe_fn)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*commit_fn)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*process_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *,
                           const dt_iop_roi_t *, const dt_iop_roi_t *);
typedef int (*process_cl_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, cl_mem, cl_mem,
                             const dt_iop_roi_t *, const dt_iop_roi_t *);
typedef void (*global_fn)(dt_iop_module_so_t *);
typedef int (*migrate_fn)(dt_iop_module_t *, const void *, int, void *, int);
typedef int (*legacy_fn)(dt_iop_module_t *, const void *, int, void **, int32_t *, int *);

static void transfer(const char *path, void *buffer, size_t size, int write)
{
  FILE *file = fopen(path, write ? "wb" : "rb");
  if(!file || (write ? fwrite(buffer, 1, size, file) : fread(buffer, 1, size, file)) != size
      || (!write && fgetc(file) != EOF) || fclose(file))
  {
    fprintf(stderr, "cannot %s %zu bytes: %s\n", write ? "write" : "read", size, path);
    exit(2);
  }
}

static int capture_band(int device, cl_mem src, cl_mem dst, int width, int height, const char *path)
{
  const float taps[] = {1.0f, 4.0f, 6.0f, 4.0f, 1.0f};
  float filter[25];
  for(int y = 0; y < 5; y++)
    for(int x = 0; x < 5; x++)
      filter[y * 5 + x] = taps[y] * taps[x] / 256.0f;

  const int decompose = dt_opencl_create_kernel(11, "denoiseprofile_decompose");
  const int synthesize = dt_opencl_create_kernel(11, "denoiseprofile_synthesize");
  const unsigned band = 1;
  const float inv_sigma2 = 1.0f;
  const dt_aligned_pixel_t threshold = {0.125f, 0.25f, 0.5f, 0.0f};
  const dt_aligned_pixel_t boost = {1.0f, 1.0f, 1.0f, 1.0f};
  cl_mem weights = dt_opencl_copy_host_to_device_constant(device, sizeof(filter), filter);
  cl_mem coarse = dt_opencl_alloc_device(device, width, height, 16);
  cl_mem detail = dt_opencl_alloc_device(device, width, height, 16);
  const size_t lanes = (size_t)width * height * 4;
  float *planes = dt_alloc_aligned(3 * lanes * sizeof(float));
  int err = -1;
  if(decompose >= 0 && synthesize >= 0 && weights && coarse && detail && planes)
  {
    err = dt_opencl_enqueue_kernel_2d_args(device, decompose, width, height, CLARG(src),
              CLARG(coarse), CLARG(detail), CLARG(width), CLARG(height), CLARG(band),
              CLARG(inv_sigma2), CLARG(weights));
    if(!err) err = dt_opencl_enqueue_kernel_2d_args(device, synthesize, width, height, CLARG(coarse),
              CLARG(detail), CLARG(dst), CLARG(width), CLARG(height), CLARG(threshold), CLARG(boost));
    if(!err) err = dt_opencl_copy_image_to_host(device, planes, coarse, width, height, 16);
    if(!err) err = dt_opencl_copy_image_to_host(device, planes + lanes, detail, width, height, 16);
    if(!err) err = dt_opencl_copy_image_to_host(device, planes + 2 * lanes, dst, width, height, 16);
    if(!err) transfer(path, planes, 3 * lanes * sizeof(float), 1);
  }
  dt_free_align(planes);
  dt_opencl_release_mem_object(weights);
  dt_opencl_release_mem_object(coarse);
  dt_opencl_release_mem_object(detail);
  if(decompose >= 0) dt_opencl_free_kernel(decompose);
  if(synthesize >= 0) dt_opencl_free_kernel(synthesize);
  return err;
}

int main(int argc, char **argv)
{
  if(argc != 9 && argc != 12 && argc != 13)
  {
    fprintf(stderr, "usage: %s plugin.dll params input output width height workers repeats\n", argv[0]);
    return 2;
  }
  HMODULE plugin = LoadLibraryA(argv[1]);
  if(!plugin)
  {
    fprintf(stderr, "LoadLibrary failed: %lu\n", GetLastError());
    return 2;
  }
  init_pipe_fn init = (init_pipe_fn)GetProcAddress(plugin, "init_pipe");
  init_pipe_fn cleanup = (init_pipe_fn)GetProcAddress(plugin, "cleanup_pipe");
  commit_fn commit = (commit_fn)GetProcAddress(plugin, "commit_params");
  process_fn run = (process_fn)GetProcAddress(plugin, "process");
  migrate_fn migrate = (migrate_fn)GetProcAddress(plugin, "legacy_params_to11");
  if(!init || !cleanup || !commit || !run || !migrate) return 2;

  const int width = atoi(argv[5]), height = atoi(argv[6]), workers = atoi(argv[7]);
  dt_iop_module_t module = {0};
  dt_dev_pixelpipe_t pipe = {0};
  dt_dev_pixelpipe_iop_t piece = {0};
  float params[PARAM_BYTES / sizeof(float)];
  float defaults[PARAM_BYTES / sizeof(float)];
  transfer(argv[2], params, sizeof(params), 0);
  memcpy(defaults, params, sizeof(params));
  module.default_params = (dt_iop_params_t *)defaults;
  if(!strcmp(argv[3], "legacy"))
  {
    if(width == 11)
    {
      legacy_fn legacy = (legacy_fn)GetProcAddress(plugin, "legacy_params");
      void *result = NULL;
      int32_t bytes = 0;
      int version = 0;
      if(!legacy || legacy(&module, params, 11, &result, &bytes, &version)
         || version != 12 || bytes != PARAM_BYTES) return 3;
      transfer(argv[4], result, bytes, 1);
      free(result);
      return 0;
    }
    // Use the shipped helper with the full physical struct extent on both sides.
    // This isolates the stray final word from the v11 serialized prefix.
    float result[PARAM_BYTES / sizeof(float)] = {0};
    if(migrate(&module, params, width, result, 11)) return 3;
    transfer(argv[4], result, PARAM_BYTES - 4, 1);
    return 0;
  }

  const gboolean use_cl = argc >= 12;
  if(use_cl)
  {
    char *dt_args[] = { argv[0], "--datadir", argv[9], "--configdir", argv[10],
                       "--cachedir", argv[11], "-d", "opencl", "--library", ":memory:", NULL };
    if(dt_init(11, dt_args, FALSE, FALSE, NULL)) return 4;
  }

  darktable.num_openmp_threads = workers;
  omp_set_dynamic(0);
  omp_set_num_threads(workers);
  pipe.type = DT_DEV_PIXELPIPE_EXPORT;
  pipe.dsc.temperature.coeffs[0] = 2.0f;
  pipe.dsc.temperature.coeffs[1] = 1.0f;
  pipe.dsc.temperature.coeffs[2] = 1.5f;
  pipe.dsc.processed_maximum[0] = 1.5f;
  pipe.dsc.processed_maximum[1] = 1.0f;
  pipe.dsc.processed_maximum[2] = 2.25f;
  piece.pipe = &pipe;
  piece.module = &module;
  piece.colors = 4;
  piece.iscale = 1.0f;
  const dt_iop_roi_t roi = { .width = width, .height = height, .scale = 1.0f };
  piece.buf_in = roi;
  const size_t size = (size_t)4 * width * height * sizeof(float);
  float *input = dt_alloc_aligned(size);
  float *output = dt_alloc_aligned(size);
  if(!input || !output) return 2;
  transfer(argv[3], input, size, 0);
  init(&module, &pipe, &piece);
  commit(&module, (dt_iop_params_t *)params, &pipe, &piece);
  const int repeats = atoi(argv[8]);
  double elapsed;
  if(use_cl)
  {
    const int device = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
    if(device < 0)
    {
      fputs("no locked OpenCL export device\n", stderr);
      return 5;
    }
    piece.pipe->devid = device;
    dt_opencl_check_tuning(device);
    dt_iop_module_so_t so = {0};
    global_fn init_global = (global_fn)GetProcAddress(plugin, "init_global");
    global_fn cleanup_global = (global_fn)GetProcAddress(plugin, "cleanup_global");
    process_cl_fn run_cl = (process_cl_fn)GetProcAddress(plugin, "process_cl");
    if(!init_global || !cleanup_global || !run_cl)
    {
      fputs("missing OpenCL module export\n", stderr);
      return 5;
    }
    init_global(&so);
    module.global_data = so.data;
    cl_mem src = dt_opencl_copy_host_to_image(device, input, width, height, 16);
    cl_mem dst = dt_opencl_alloc_device(device, width, height, 16);
    if(!src || !dst)
    {
      fprintf(stderr, "OpenCL image allocation on device %d: src=%p dst=%p\n", device, src, dst);
      return 5;
    }
    if(argc == 13)
    {
      const int error = capture_band(device, src, dst, width, height, argv[4]);
      dt_opencl_release_mem_object(src);
      dt_opencl_release_mem_object(dst);
      cleanup_global(&so);
      dt_opencl_unlock_device(device);
      cleanup(&module, &pipe, &piece);
      dt_free_align(input);
      dt_free_align(output);
      dt_cleanup();
      return error ? 5 : 0;
    }
    int error = run_cl(&module, &piece, src, dst, &roi, &roi);
    dt_opencl_finish(device);
    const double start = omp_get_wtime();
    for(int i = 0; !error && i < repeats; i++)
    {
      error = run_cl(&module, &piece, src, dst, &roi, &roi);
      dt_opencl_finish(device);
    }
    elapsed = omp_get_wtime() - start;
    if(!error) error = dt_opencl_copy_image_to_host(device, output, dst, width, height, 16);
    dt_opencl_release_mem_object(src);
    dt_opencl_release_mem_object(dst);
    cleanup_global(&so);
    dt_opencl_unlock_device(device);
    if(error)
    {
      fprintf(stderr, "OpenCL capture failed: %d\n", error);
      return 5;
    }
  }
  else
  {
    run(&module, &piece, input, output, &roi, &roi);
    const double start = omp_get_wtime();
    for(int i = 0; i < repeats; i++)
      run(&module, &piece, input, output, &roi, &roi);
    elapsed = omp_get_wtime() - start;
  }
  fprintf(stdout, "%.6f ms\n", elapsed * 1000 / repeats);
  transfer(argv[4], output, size, 1);
  cleanup(&module, &pipe, &piece);
  dt_free_align(input);
  dt_free_align(output);
  if(use_cl) dt_cleanup();
  return 0;
}
