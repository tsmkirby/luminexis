/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/guided_filter.h"
#include "common/opencl.h"
#include <stdint.h>
#include <stdio.h>

int main(int argc, char **argv)
{
  if(argc != 5) return 2;
  char *args[] = { argv[0], "--datadir", argv[2], "--configdir", argv[3],
                  "--cachedir", argv[4], "--library", ":memory:", "-d", "opencl", NULL };
  if(dt_init(11, args, FALSE, FALSE, NULL)) return 3;
  const int dev = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
  if(dev < 0) return 4;
  dt_opencl_check_tuning(dev);
  FILE *file = fopen(argv[1], "wb");
  if(!file) return 2;
  const uint32_t sizes[][2] = { {3, 3}, {17, 13}, {87, 66}, {523, 37}, {23, 19} };
  const uint32_t radii[] = { 1, 3, 7 };
  const float weights[] = { 1.0f, 10.0f, 100.0f };
  const float sqrt_eps[] = { 1.0f, 0.5f, 1.0f };
  const uint32_t cases = G_N_ELEMENTS(sizes);
  fwrite("LXGF", 1, 4, file);
  fwrite(&cases, sizeof(cases), 1, file);
  for(uint32_t s = 0; s < cases; s++)
  {
    const uint32_t w = sizes[s][0], h = sizes[s][1];
    const size_t n = (size_t)w * h;
    float *guide = dt_alloc_align_float(4 * n);
    float *mask = dt_alloc_align_float(n);
    float *out = dt_alloc_align_float(n);
    if(!guide || !mask || !out) return 5;
    for(size_t i = 0; i < n; i++)
    {
      mask[i] = ((int)((i * 73 + i / w * 19) % 401) - 11) * (1.0f / 400.0f);
      for(int c = 0; c < 4; c++)
      {
        const float g = ((int)((i * (31 + c * 9) + i / w * (11 + c * c) + c * 33) % 655) - 15)
                        * (1.0f / 512.0f);
        guide[4*i+c] = s == 4 ? 166.3f * g - 53.7f : g;
      }
    }
    cl_mem image = dt_opencl_copy_host_to_image(dev, guide, w, h, 16);
    cl_mem src = dt_opencl_copy_host_to_image(dev, mask, w, h, 4);
    cl_mem dst = dt_opencl_alloc_device(dev, w, h, 4);
    if(!image || !src || !dst) return 5;
    fwrite(sizes[s], sizeof(uint32_t), 2, file);
    fwrite(guide, sizeof(float), 4 * n, file);
    fwrite(mask, sizeof(float), n, file);
    for(uint32_t j = 0; j < G_N_ELEMENTS(radii); j++)
    {
      fwrite(&radii[j], sizeof(uint32_t), 1, file);
      fwrite(&weights[j], sizeof(float), 1, file);
      fwrite(&sqrt_eps[j], sizeof(float), 1, file);
      if(guided_filter_cl(dev, image, src, dst, w, h, 4, radii[j], sqrt_eps[j], weights[j], 0.0f, 1.0f)
         || dt_opencl_copy_image_to_host(dev, out, dst, w, h, 4)) return 6;
      if(fwrite(out, sizeof(float), n, file) != n) return 7;
    }
    dt_opencl_release_mem_object(image);
    dt_opencl_release_mem_object(src);
    dt_opencl_release_mem_object(dst);
    dt_free_align(guide);
    dt_free_align(mask);
    dt_free_align(out);
  }
  dt_opencl_unlock_device(dev);
  dt_cleanup();
  return fclose(file) ? 7 : 0;
}
