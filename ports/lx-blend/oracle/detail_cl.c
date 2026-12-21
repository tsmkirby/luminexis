/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/gaussian.h"
#include "develop/blend.h"
#include <stdint.h>
#include <stdio.h>

int main(int argc, char **argv)
{
  if(argc != 5) return 2;
  char *args[] = { argv[0], "--datadir", argv[2], "--configdir", argv[3],
                  "--cachedir", argv[4], "--library", ":memory:", NULL };
  if(dt_init(9, args, FALSE, FALSE, NULL)) return 3;
  const int dev = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
  if(dev < 0) return 4;
  dt_opencl_check_tuning(dev);
  const dt_blendop_cl_global_t *kernel = darktable.opencl->blendop;
  FILE *file = fopen(argv[1], "wb");
  if(!file) return 2;
  fwrite("LXDT", 1, 4, file);
  const int32_t sizes[][2] = { {3, 3}, {17, 13}, {87, 66}, {523, 37} };
  const uint32_t cases = G_N_ELEMENTS(sizes);
  fwrite(&cases, sizeof(cases), 1, file);
  for(unsigned s = 0; s < cases; s++)
  {
    const int w = sizes[s][0], h = sizes[s][1];
    const size_t n = (size_t)w * h, bytes = n * sizeof(float);
    float *input = dt_alloc_align_float(4 * n), *out = dt_alloc_align_float(n);
    if(!input || !out) return 5;
    for(size_t i = 0; i < n; i++)
      for(int c = 0; c < 4; c++)
        input[4*i+c] = ((int)((i * (31 + c * 9) + i / w * (11 + c * c) + c * 33) % 655) - 15)
                       * (1.0f / 512.0f);
    fwrite(sizes[s], sizeof(int32_t), 2, file);
    fwrite(input, sizeof(float), 4 * n, file);
    cl_mem image = dt_opencl_copy_host_to_image(dev, input, w, h, 16);
    cl_mem lum = dt_opencl_alloc_device_buffer(dev, bytes);
    cl_mem scharr = dt_opencl_alloc_device_buffer(dev, bytes);
    cl_mem response = dt_opencl_alloc_device_buffer(dev, bytes);
    cl_mem detail = dt_opencl_alloc_device_buffer(dev, bytes);
    if(!image || !lum || !scharr || !response || !detail) return 5;
    for(int j = 0; j < 2; j++)
    {
      const float temperature[] = { j ? 1.73f : 1.0f, 1.0f, j ? 2.39f : 1.0f };
      const float wb[] = { 1.0f / temperature[0], 1.0f, 1.0f / temperature[2], 1.0f };
      const float level = j ? -0.3175f : 0.54375f;
      const float threshold = 0.005f * (j ? 1.0f - sqrtf(fabsf(level)) : level * level);
      const int positive = level > 0.0f;
      fwrite(temperature, sizeof(float), 3, file);
      fwrite(&level, sizeof(float), 1, file);
      if(dt_opencl_enqueue_kernel_2d_args(dev, kernel->kernel_calc_Y0_mask, w, h,
           CLARG(lum), CLARG(image), CLARG(w), CLARG(h), CLARG(wb))
         || dt_opencl_enqueue_kernel_2d_args(dev, kernel->kernel_calc_scharr_mask, w, h,
           CLARG(lum), CLARG(scharr), CLARG(w), CLARG(h))
         || dt_opencl_enqueue_kernel_2d_args(dev, kernel->kernel_calc_blend, w, h,
           CLARG(scharr), CLARG(response), CLARG(w), CLARG(h), CLARG(threshold), CLARG(positive))
         || dt_gaussian_fast_blur_cl_buffer(dev, response, detail, w, h, 2.0f, 1, 0.0f, 1.0f))
        return 6;
      cl_mem planes[] = { lum, scharr, response, detail };
      for(unsigned i = 0; i < G_N_ELEMENTS(planes); i++)
      {
        if(dt_opencl_read_buffer_from_device(dev, out, planes[i], 0, bytes, TRUE)) return 6;
        if(fwrite(out, sizeof(float), n, file) != n) return 7;
      }
    }
    dt_opencl_release_mem_object(image);
    dt_opencl_release_mem_object(lum);
    dt_opencl_release_mem_object(scharr);
    dt_opencl_release_mem_object(response);
    dt_opencl_release_mem_object(detail);
    dt_free_align(input);
    dt_free_align(out);
  }
  dt_opencl_unlock_device(dev);
  dt_cleanup();
  return fclose(file) ? 7 : 0;
}
