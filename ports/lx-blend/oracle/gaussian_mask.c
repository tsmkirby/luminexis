/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/gaussian.h"
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int compare_time(const void *a, const void *b)
{
  const double x = *(const double *)a, y = *(const double *)b;
  return (x > y) - (x < y);
}

int main(int argc, char **argv)
{
  if(argc != 7) return 2;
  const int threads = atoi(argv[1]);
  const int bench = !strcmp(argv[6], "bench");
  char *args[] = { argv[0], "--datadir", argv[3], "--configdir", argv[4],
                  "--cachedir", argv[5], "--library", ":memory:", NULL };
  if(dt_init(9, args, FALSE, FALSE, NULL)) return 3;
  omp_set_dynamic(0);
  omp_set_num_threads(threads);
  darktable.num_openmp_threads = threads;
  const int dev = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
  if(dev < 0) return 4;
  dt_opencl_check_tuning(dev);
  const float min[] = { 0.0f }, max[] = { 1.0f };
  const uint32_t cases[][3] = { { 3, 3, 0 }, { 17, 13, 1 }, { 87, 66, 2 },
    { 523, 37, 3 }, { 61, 89, 4 }, { 33, 25, 5 }, { 2048, 1536, 2 } };
  const float sigmas[] = { 0.37f, 1.82875f, 2.375f, 4.75f, 8.0f, 12.0f };
  FILE *file = fopen(argv[2], "wb");
  if(!file) return 2;
  fwrite("LXGB", 1, 4, file);
  const uint32_t count = bench ? 1 : G_N_ELEMENTS(cases) - 1;
  fwrite(&count, sizeof(count), 1, file);
  for(uint32_t i = 0; i < count; ++i)
  {
    const uint32_t *shape = cases[bench ? G_N_ELEMENTS(cases) - 1 : i];
    const uint32_t w = shape[0], h = shape[1];
    const float sigma = sigmas[shape[2]];
    const size_t n = (size_t)w * h;
    float *input = dt_alloc_align_float(n);
    float *output = dt_alloc_align_float(n);
    if(!input || !output) return 5;
    for(size_t p = 0; p < n; ++p)
      input[p] = ((int)((p * 73 + p / w * 19) % 401) - 11) * (1.0f / 400.0f);
    input[0] = 0.0f;
    input[1] = 16.0f * FLT_EPSILON;
    input[2] = 1.0f;
    cl_mem src = dt_opencl_copy_host_to_image(dev, input, w, h, sizeof(float));
    cl_mem dst = dt_opencl_alloc_device(dev, w, h, sizeof(float));
    dt_gaussian_cl_t *gpu = dt_gaussian_init_cl(dev, w, h, 1, max, min, sigma, 0);
    dt_gaussian_t *cpu = dt_gaussian_init(w, h, 1, max, min, sigma, 0);
    if(!src || !dst || !gpu || !cpu) return 5;
    if(!dt_opencl_finish(dev)) return 6;
    if(bench)
    {
      double cpu_times[21], cl_times[21];
      for(int run = -5; run < 21; ++run)
      {
        double start = dt_get_wtime();
        dt_gaussian_blur(cpu, input, output);
        if(run >= 0) cpu_times[run] = (dt_get_wtime() - start) * 1000.0;
        start = dt_get_wtime();
        if(dt_gaussian_blur_cl(gpu, src, dst) || !dt_opencl_finish(dev)) return 6;
        if(run >= 0) cl_times[run] = (dt_get_wtime() - start) * 1000.0;
      }
      qsort(cpu_times, 21, sizeof(double), compare_time);
      qsort(cl_times, 21, sizeof(double), compare_time);
      printf("Gaussian %ux%u sigma %.3f: CPU %d workers %.3f ms, resident OpenCL %.3f ms\n",
             w, h, sigma, threads, cpu_times[10], cl_times[10]);
    }
    if(dt_gaussian_blur_cl(gpu, src, dst)
       || dt_opencl_copy_image_to_host(dev, output, dst, w, h, sizeof(float))) return 6;
    fwrite(shape, sizeof(*shape), 2, file);
    fwrite(&sigma, sizeof(sigma), 1, file);
    fwrite(input, sizeof(*input), n, file);
    fwrite(output, sizeof(*output), n, file);
    dt_gaussian_free(cpu);
    dt_gaussian_free_cl(gpu);
    dt_opencl_release_mem_object(src);
    dt_opencl_release_mem_object(dst);
    dt_free_align(input);
    dt_free_align(output);
  }
  dt_opencl_unlock_device(dev);
  dt_cleanup();
  return fclose(file) ? 7 : 0;
}
