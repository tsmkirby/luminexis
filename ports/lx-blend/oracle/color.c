/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "develop/blend.h"
#include "develop/imageop.h"
#include "common/iop_order.h"
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void write_bytes(FILE *file, const void *data, size_t size)
{
  if(fwrite(data, 1, size, file) != size)
  {
    perror("color capture write");
    exit(2);
  }
}

static float unit_sample(void)
{
  static uint32_t seed = 0xe6408357;
  seed ^= seed << 13;
  seed ^= seed >> 17;
  seed ^= seed << 5;
  return (float)(seed >> 8) * 0x1p-24f;
}

static void fill_pixels(float *pixels, size_t count, int lab)
{
  static const float edges[] = {
    -2.0f, -0x1p-149f, -0.0f, 0.0f, 0x1p-149f, 5e-7f, 1e-6f,
    0.125f, 0.49999997f, 0.5f, 0.50000006f, 0.99999994f, 1.0f, 1.00000012f,
    2.0f, 8.0f
  };
  const size_t edge_count = sizeof(edges) / sizeof(*edges);
  for(size_t i = 0; i < count; ++i)
  {
    for(size_t lane = 0; lane < 3; ++lane)
    {
      float v = unit_sample() * 3.5f - 1.0f;
      if(i % 29 < edge_count)
        v = edges[(i % 29 + lane * (i % 2 ? 3 : 0)) % edge_count];
      pixels[4 * i + lane] = v * (lab ? (lane == 0 ? 100.0f : 128.0f) : 1.0f);
    }
    pixels[4 * i + 3] = unit_sample();
  }
}

typedef void (*blend_fn)(dt_dev_pixelpipe_iop_t *, const float *, float *,
                         const dt_iop_roi_t *, const dt_iop_roi_t *, const float *,
                         dt_dev_pixelpipe_display_mask_t);

static int capture_lab_masks(FILE *file, dt_dev_pixelpipe_iop_t *piece, const float *a, const float *b,
                             const dt_iop_roi_t *ri, const dt_iop_roi_t *ro, const float *form, float *mask)
{
  dt_develop_blend_params_t *params = piece->blendop_data;
  params->blend_cst = DEVELOP_BLEND_CS_LAB;
  const unsigned channels[] = { 0, 1, 2, 4, 5, 6, 8, 9, 12, 13 };
  const size_t channel_count = sizeof(channels) / sizeof(*channels);
  const unsigned all = DEVELOP_BLENDIF_Lab_MASK;
  const size_t samples = (size_t)ro->width * ro->height;
  // Single channels, mixed polarities and whole-span cancellation.
  for(unsigned test = 0; test < channel_count + 4; ++test)
    for(unsigned polarity = 0; polarity < 2; ++polarity)
      for(unsigned combine = 0; combine < 4; ++combine)
      {
        for(unsigned i = 0; i < 16; ++i)
        {
          const float shift = 0.03125f * (i % 3);
          const float range[] = { 0.125f + shift, 0.375f, 0.625f, 0.875f - shift };
          memcpy(params->blendif_parameters + 4 * i, range, sizeof(range));
        }
        const unsigned active = test < channel_count ? 1u << channels[test]
                              : test == channel_count ? all
                              : test == channel_count + 1 ? 0x2111u : 0;
        const unsigned inverted = polarity ? (all ^ 0x1012u) : 0x1012u;
        params->blendif = active | ((inverted ^ ((combine & 2) ? all : 0)) << 16);
        if(test < channel_count)
          params->blendif = active | (((polarity ? active : 0) ^ ((combine & 2) ? all : 0)) << 16);
        if(test == channel_count + 2) params->blendif = 0;
        params->mask_mode = test == channel_count + 3 ? DEVELOP_MASK_MASK
                                                    : DEVELOP_MASK_MASK_CONDITIONAL;
        params->mask_combine = combine;
        params->opacity = polarity ? 73.759f : 100.0f;
        const uint32_t flags[] = { params->blendif, params->mask_mode, params->mask_combine };
        memcpy(mask, form, samples * sizeof(float));
        dt_develop_blendif_lab_make_mask(piece, a, b, ri, ro, mask);
        write_bytes(file, flags, sizeof(flags));
        write_bytes(file, &params->opacity, sizeof(float));
        write_bytes(file, params->blendif_parameters, sizeof(params->blendif_parameters));
        write_bytes(file, mask, samples * sizeof(float));
      }
  return (channel_count + 4) * 2 * 4;
}

int main(int argc, char **argv)
{
  if(argc != 4 && (argc != 5 || strcmp(argv[4], "lab-mask"))) return 2;
  const int lab_mask = argc == 5;
  const int workers = atoi(argv[1]);
  const unsigned space = atoi(argv[2]);
  const blend_fn blend[] = {
    dt_develop_blendif_rgb_jzczhz_blend,
    dt_develop_blendif_rgb_hsl_blend,
    dt_develop_blendif_lab_blend
  };
  if((workers != 1 && workers != 8) || space >= sizeof(blend) / sizeof(*blend) || (lab_mask && space != 2)) return 2;
  FILE *file = fopen(argv[3], "wb");
  if(!file) return 2;
  omp_set_dynamic(0);
  omp_set_num_threads(workers);
  darktable.num_openmp_threads = workers;
  dt_iop_order_entry_t colorin = { .o.iop_order = 1, .operation = "colorin" };
  dt_iop_order_entry_t colorout = { .o.iop_order = 3, .operation = "colorout" };
  GList tail = { .data = &colorout };
  GList head = { .data = &colorin, .next = &tail };
  tail.prev = &head;
  dt_develop_t dev = { .iop_order_list = &head };
  dt_iop_module_t module = { .dev = &dev, .iop_order = 2 };
  dt_dev_pixelpipe_t pipe = { 0 };
  dt_develop_blend_params_t params = { 0 };
  dt_dev_pixelpipe_iop_t piece = {
    .pipe = &pipe, .module = &module, .blendop_data = &params, .colors = 4
  };
  for(int lane = 0; lane < 16; ++lane)
    params.blendif_boost_factors[lane] = (lane - 7) * 0.3125f;
  const uint32_t widths[] = { 1, 2, 3, 4, 5, 7, 8, 9, 17, 67, 256 };
  const float exposures[] = { 0.0f, -2.5f, 1.75f };
  const uint32_t header[] = { space, sizeof(widths) / sizeof(*widths) };
  write_bytes(file, lab_mask ? "LXM1" : "LXC2", 4);
  write_bytes(file, header, sizeof(header));
  write_bytes(file, params.blendif_boost_factors, sizeof(params.blendif_boost_factors));
  for(unsigned shape = 0; shape < header[1]; ++shape)
  {
    const uint32_t width = widths[shape], height = width >= 256 ? 67 : 13;
    const uint32_t x = 3, y = 2, iw = width + x + 1, ih = height + y + 1;
    const size_t input_count = (size_t)iw * ih, count = (size_t)width * height;
    const dt_iop_roi_t ri = { .x = -5, .y = 8, .width = iw, .height = ih, .scale = 0.5f };
    const dt_iop_roi_t ro = { .x = ri.x + x, .y = ri.y + y, .width = width, .height = height,
                              .scale = ri.scale };
    float *a = dt_alloc_align_float(input_count * 4);
    float *b = dt_alloc_align_float(count * 4);
    float *out = dt_alloc_align_float(count * 4);
    float *mask = dt_alloc_align_float(count);
    if(!a || !b || !out || !mask) return 2;
    fill_pixels(a, input_count, space == 2);
    fill_pixels(b, count, space == 2);
    static const float weights[] = { -0.0f, 0.0f, 0x1p-149f, 0.25f, 0.5f, 1.0f };
    for(size_t i = 0; i < count; ++i)
      mask[i] = i % 17 < 6 ? weights[i % 17] : unit_sample();

    const uint32_t arithmetic_cases = 512 * (space == 0 ? 3 : 1);
    const uint32_t cases = lab_mask ? 112 : arithmetic_cases + 34 * 2;
    const uint32_t dims[] = { width, height, x, y, iw, ih, cases };
    write_bytes(file, dims, sizeof(dims));
    write_bytes(file, a, input_count * 4 * sizeof(float));
    write_bytes(file, b, count * 4 * sizeof(float));
    write_bytes(file, mask, count * sizeof(float));
    if(lab_mask)
    {
      if(capture_lab_masks(file, &piece, a, b, &ri, &ro, mask, out) != cases) return 2;
    }
    for(uint32_t i = 0; !lab_mask && i < cases; ++i)
    {
      uint32_t request = 0;
      params.blend_mode = DEVELOP_BLEND_NORMAL2;
      params.blend_parameter = 0.0f;
      pipe.mask_display = 0;
      if(i < arithmetic_cases)
      {
        params.blend_mode = (i / 2) % 256;
        if(i % 2) params.blend_mode |= DEVELOP_BLEND_REVERSE;
        params.blend_parameter = exposures[i / 512];
      }
      else
      {
        const uint32_t display = i - arithmetic_cases;
        pipe.mask_display = display % 2;
        request = (display / 2) * 4;
      }
      const uint32_t flags[] = { params.blend_mode, request, pipe.mask_display };
      memcpy(out, b, count * 4 * sizeof(float));
      blend[space](&piece, a, out, &ri, &ro, mask, request);
      write_bytes(file, flags, sizeof(flags));
      write_bytes(file, &params.blend_parameter, sizeof(float));
      write_bytes(file, out, count * 4 * sizeof(float));
    }
    dt_free_align(a);
    dt_free_align(b);
    dt_free_align(out);
    dt_free_align(mask);
  }
  return fclose(file) ? 2 : 0;
}
