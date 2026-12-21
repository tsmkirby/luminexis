/* Offscreen direct calls into the installed darktable 5.6.2 rotatepixels plugin. */
#include <winsock2.h>
#include <windows.h>
#include <omp.h>
#include <stdio.h>
#include "common/darktable.h"
#include "control/conf.h"
#include "develop/develop.h"
#include "develop/imageop.h"

typedef struct { uint32_t rx, ry; float angle; } params_t;
typedef void (*init_fn)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef void (*commit_fn)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
typedef gboolean (*points_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, float *, size_t);
typedef void (*pixels_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *,
                         const dt_iop_roi_t *, const dt_iop_roi_t *);
typedef void (*mask_fn)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const float *, float *,
                        const dt_iop_roi_t *, const dt_iop_roi_t *);

#define LOAD(type, variable, symbol) \
  type variable = (type)GetProcAddress(plugin, #symbol); \
  if(!variable) { fprintf(stderr, "missing export: %s\n", #symbol); return 2; }

static void put(FILE *file, const void *data, size_t size)
{
  if(fwrite(data, 1, size, file) != size) exit(3);
}

int main(int argc, char **argv)
{
  if(argc != 8)
  {
    fprintf(stderr, "usage: capture plugin config output interpolation workers repeats input\n");
    return 2;
  }
  HMODULE plugin = LoadLibraryA(argv[1]);
  if(!plugin) { fprintf(stderr, "LoadLibrary: %lu\n", GetLastError()); return 2; }
  LOAD(init_fn, init, init_pipe);
  LOAD(init_fn, cleanup, cleanup_pipe);
  LOAD(commit_fn, commit, commit_params);
  LOAD(__typeof__(((dt_iop_module_t *)0)->reload_defaults), defaults, reload_defaults);
  LOAD(__typeof__(((dt_iop_module_t *)0)->modify_roi_out), roi_out, modify_roi_out);
  LOAD(__typeof__(((dt_iop_module_t *)0)->modify_roi_in), roi_in, modify_roi_in);
  LOAD(points_fn, forward, distort_transform);
  LOAD(points_fn, backward, distort_backtransform);
  LOAD(mask_fn, mask, distort_mask);
  LOAD(pixels_fn, process_cpu, process);

  const int workers = atoi(argv[5]), repeats = atoi(argv[6]);
  darktable.num_openmp_threads = workers;
  omp_set_dynamic(0);
  omp_set_num_threads(workers);

  dt_conf_t config = {0};
  darktable.conf = &config;
  dt_conf_init(&config, argv[2], FALSE, NULL);
  dt_conf_set_string("plugins/lighttable/export/pixel_interpolator", argv[4]);

  FILE *request = fopen(argv[7], "rb");
  if(!request) return 3;
  struct {
    uint32_t position;
    float aspect, iscale;
    dt_iop_roi_t full_in, supplied, requested;
    params_t override;
    uint32_t explicit_params, before_commit, points_count;
  } call;
  if(fread(&call, sizeof(call), 1, request) != 1) return 3;
  dt_develop_t dev = {0};
  dt_iop_module_t module = {0};
  dt_dev_pixelpipe_t pipe = {0};
  dt_dev_pixelpipe_iop_t piece = {0};
  params_t params;
  module.dev = &dev;
  dev.image_storage.fuji_rotation_pos = call.position;
  dev.image_storage.pixel_aspect_ratio = call.aspect;
  module.default_params = (dt_iop_params_t *)&params;
  defaults(&module);
  params_t actual = call.explicit_params ? call.override : params;
  piece.module = &module;
  piece.pipe = &pipe;
  piece.colors = 4;
  piece.enabled = call.before_commit;
  piece.iscale = call.iscale;
  piece.buf_in = call.full_in;
  init(&module, &pipe, &piece);
  commit(&module, (dt_iop_params_t *)&actual, &pipe, &piece);
  dt_iop_roi_t full_out, required;
  roi_out(&module, &piece, &full_out, &call.full_in);
  if(call.requested.width == 0) call.requested = full_out;
  roi_in(&module, &piece, &call.requested, &required);
  if(call.supplied.width == 0) call.supplied = required;

  const size_t points_bytes = call.points_count * 2 * sizeof(float);
  float *p = dt_alloc_aligned(points_bytes), *q = dt_alloc_aligned(points_bytes);
  if(!p || !q || fread(p, 1, points_bytes, request) != points_bytes) return 3;
  memcpy(q, p, points_bytes);
  uint32_t transformed = forward(&module, &piece, p, call.points_count);
  uint32_t backtransformed = backward(&module, &piece, q, call.points_count);

  const size_t input_count = (size_t)call.supplied.width * call.supplied.height * 4;
  const size_t output_count = (size_t)call.requested.width * call.requested.height * 4;
  float *input = dt_alloc_aligned(input_count * sizeof(float));
  float *output = dt_alloc_aligned(output_count * sizeof(float));
  float *masked = dt_alloc_aligned(output_count * sizeof(float) / 4);
  if(!input || !output || !masked || fread(input, sizeof(float), input_count, request) != input_count)
    return 3;
  fclose(request);
  memset(masked, 0xff, output_count * sizeof(float) / 4);
  mask(&module, &piece, input, masked, &call.supplied, &call.requested);

  process_cpu(&module, &piece, input, output, &call.supplied, &call.requested);
  LARGE_INTEGER frequency;
  QueryPerformanceFrequency(&frequency);
  for(int i = 0; i < repeats; i++)
  {
    LARGE_INTEGER start, end;
    QueryPerformanceCounter(&start);
    process_cpu(&module, &piece, input, output, &call.supplied, &call.requested);
    QueryPerformanceCounter(&end);
    printf("cpu_ms=%.6f\n", 1000.0 * (double)(end.QuadPart - start.QuadPart) / frequency.QuadPart);
  }

  FILE *result = fopen(argv[3], "wb");
  if(!result) return 3;
  uint32_t flags[] = { module.default_enabled, piece.enabled, transformed, backtransformed,
                       GetProcAddress(plugin, "process_cl") != NULL };
  put(result, &params, sizeof(params));
  put(result, flags, sizeof(flags));
  put(result, piece.data, 24);
  put(result, &full_out, sizeof(full_out));
  put(result, &required, sizeof(required));
  put(result, p, points_bytes);
  put(result, q, points_bytes);
  put(result, masked, output_count * sizeof(float) / 4);
  put(result, output, output_count * sizeof(float));
  fclose(result);
  cleanup(&module, &pipe, &piece);
  dt_free_align(p);
  dt_free_align(q);
  dt_free_align(input);
  dt_free_align(output);
  dt_free_align(masked);
  return 0;
}

