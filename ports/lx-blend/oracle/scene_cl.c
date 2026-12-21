/* SPDX-License-Identifier: GPL-3.0-or-later */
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
  const int kernel = darktable.opencl->blendop->kernel_blendop_rgb_jzczhz;
  const int width = 17, height = 9, iw = 22, ih = 12, offsets[] = { 3, 2 };
  const size_t output_n = (size_t)width * height, input_n = (size_t)iw * ih;
  float *input = dt_alloc_align_float(input_n * 4);
  float *processed = dt_alloc_align_float(output_n * 4);
  float *mask = dt_alloc_align_float(output_n);
  float *out = dt_alloc_align_float(output_n * 4);
  if(!input || !processed || !mask || !out) return 5;
  for(size_t i = 0; i < input_n; i++)
    for(int c = 0; c < 4; c++)
      input[4 * i + c] = 0.125f + ((i * 71 + c * 117) % 353) * 0.00390625f;
  for(size_t i = 0; i < output_n; i++)
  {
    mask[i] = (i * 811 % 1025) * (1.0f / 1024.0f);
    for(int c = 0; c < 4; c++)
      processed[4 * i + c] = 0.125f + ((i * 89 + c * 101) % 353) * 0.00390625f;
  }
  // Simultaneously small operands exercise the denominator clamps while
  // preserving absolute sensitivity for all selectors in the same capture.
  const int input_start = 4 * (offsets[1] * iw + offsets[0]);
  for(int c = 0; c < 3; c++)
  {
    input[input_start + 4 + c] = c == 0 ? 0.0f : c == 1 ? -0x1p-20f : 0x1p-25f;
    processed[4 + c] = c == 0 ? -0x1p-20f : c == 1 ? 0.0f : 0x1p-24f;
  }
  mask[1] = 0.75f;
  mask[output_n - 1] = 1.0f;
  cl_mem a = dt_opencl_copy_host_to_image(dev, input, iw, ih, 16);
  cl_mem b = dt_opencl_copy_host_to_image(dev, processed, width, height, 16);
  cl_mem weights = dt_opencl_copy_host_to_image(dev, mask, width, height, 4);
  cl_mem result = dt_opencl_alloc_device(dev, width, height, 16);
  if(!a || !b || !weights || !result) return 5;
  FILE *file = fopen(argv[1], "wb");
  if(!file) return 2;
  fwrite("LXSC", 1, 4, file);
  const uint32_t meta[] = { width, height, offsets[0], offsets[1], iw, ih, 256 * 2 * 3 * 2 };
  fwrite(meta, sizeof(*meta), G_N_ELEMENTS(meta), file);
  fwrite(input, sizeof(*input), input_n * 4, file);
  fwrite(processed, sizeof(*processed), output_n * 4, file);
  fwrite(mask, sizeof(*mask), output_n, file);
  for(int ev = -1; ev <= 1; ev++)
    for(uint32_t mode = 0; mode < 256; mode++)
      for(uint32_t reverse = 0; reverse < 2; reverse++)
        for(int display = 0; display < 2; display++)
        {
          const uint32_t selector = mode | (reverse << 31);
          const float exposure = ev, scale = exp2f(exposure);
          if(dt_opencl_enqueue_kernel_2d_args(dev, kernel, width, height,
               CLARG(a), CLARG(b), CLARG(weights), CLARG(result), CLARG(width), CLARG(height),
               CLARG(selector), CLARG(scale), CLARG(offsets), CLARG(display))
             || dt_opencl_copy_image_to_host(dev, out, result, width, height, 16)) return 6;
          fwrite(&selector, sizeof(selector), 1, file);
          fwrite(&exposure, sizeof(exposure), 1, file);
          fwrite(&display, sizeof(display), 1, file);
          fwrite(out, sizeof(*out), output_n * 4, file);
        }
  dt_opencl_release_mem_object(a);
  dt_opencl_release_mem_object(b);
  dt_opencl_release_mem_object(weights);
  dt_opencl_release_mem_object(result);
  dt_free_align(input);
  dt_free_align(processed);
  dt_free_align(mask);
  dt_free_align(out);
  dt_opencl_unlock_device(dev);
  dt_cleanup();
  return fclose(file) ? 7 : 0;
}
