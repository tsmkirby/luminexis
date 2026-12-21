/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "common/gaussian.h"
#include "common/guided_filter.h"
#include "develop/blend.h"
#include "develop/imageop.h"
#include "develop/masks.h"
#include <omp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int write_mask(FILE *file, const float *mask, size_t count)
{
  return mask && fwrite(mask, sizeof(*mask), count, file) == count;
}

int main(int argc, char **argv)
{
  if(argc != 3) return 2;
  omp_set_dynamic(0);
  omp_set_num_threads(atoi(argv[1]));
  darktable.num_openmp_threads = atoi(argv[1]);
  FILE *file = fopen(argv[2], "wb");
  if(!file) return 2;
  fwrite("LXR2", 1, 4, file);
  const int sizes[][2] = { {3, 3}, {17, 13}, {87, 66}, {523, 37} };
  const int32_t shapes = G_N_ELEMENTS(sizes);
  fwrite(&shapes, sizeof(shapes), 1, file);
  dt_develop_t dev = {0};
  dt_dev_pixelpipe_t pipe = { .store_all_raster_masks = TRUE };
  dt_develop_blend_params_t params = {
    .blend_cst = DEVELOP_BLEND_CS_RAW, .mask_mode = DEVELOP_MASK_ENABLED | DEVELOP_MASK_RASTER
  };
  dt_iop_module_t source = { .dev = &dev, .iop_order = 1, .blend_params = &params, .op = "source" };
  dt_iop_module_t sink = { .dev = &dev, .iop_order = 2, .blend_params = &params, .op = "sink" };
  sink.raster_mask.sink.source = &source;
  sink.raster_mask.sink.id = 19;
  dt_dev_pixelpipe_iop_t a = {
    .module = &source, .pipe = &pipe, .colors = 1, .iscale = 1.0f, .enabled = TRUE,
    .raster_masks = g_hash_table_new(g_direct_hash, g_direct_equal)
  };
  dt_dev_pixelpipe_iop_t b = {
    .module = &sink, .pipe = &pipe, .colors = 1, .iscale = 1.0f, .enabled = TRUE,
    .blendop_data = &params, .raster_masks = g_hash_table_new_full(g_direct_hash, g_direct_equal, NULL, dt_free_align)
  };
  GList nodes[2] = { { .data = &a, .next = &nodes[1] }, { .data = &b, .prev = &nodes[0] } };
  pipe.nodes = nodes;
  for(int i = 0; i < shapes; i++)
  {
    const int w = sizes[i][0], h = sizes[i][1];
    const size_t n = (size_t)w * h;
    const dt_iop_roi_t roi = { .width = w, .height = h, .scale = i == 1 ? 0.77f : 1.0f };
    a.processed_roi_in = a.processed_roi_out = b.processed_roi_in = b.processed_roi_out = roi;
    float *mask = dt_alloc_align_float(n);
    float *tmp = dt_alloc_align_float(n);
    float *input = dt_alloc_align_float(n);
    float *rgb = dt_alloc_align_float(4 * n);
    for(size_t p = 0; p < n; p++)
    {
      mask[p] = ((int)((p * 73 + p / w * 19) % 401) - 11) * (1.0f / 400.0f);
      input[p] = 1.0f;
      for(int c = 0; c < 4; c++)
        rgb[4*p+c] = ((int)((p * (31 + c * 9) + p / w * (11 + c * c) + c * 33) % 655) - 15) * (1.0f / 512.0f);
    }
    mask[0] = 0.0f;
    mask[1] = 16.0f * FLT_EPSILON;
    mask[2] = 1.0f;
    const float sigma = 2.375f * roi.scale / b.iscale;
    const float max[] = { 1.0f }, min[] = { 0.0f };
    dt_gaussian_t *g = dt_gaussian_init(w, h, 1, max, min, sigma, 0);
    if(!g) return 3;
    dt_gaussian_blur(g, mask, tmp);
    dt_gaussian_free(g);
    fwrite(sizes[i], sizeof(int), 2, file);
    fwrite(&roi.scale, sizeof(roi.scale), 1, file);
    if(!write_mask(file, mask, n) || !write_mask(file, tmp, n) || !write_mask(file, rgb, 4 * n)) return 3;
    const float weights[] = { 1.0f, 10.0f, 100.0f };
    const int windows[] = { 1, 3, 7 };
    for(int j = 0; j < 3; j++)
    {
      guided_filter(rgb, mask, tmp, w, h, 4, windows[j], j == 1 ? 0.5f : 1.0f, weights[j], 0.0f, 1.0f);
      if(!write_mask(file, tmp, n)) return 3;
    }
    pipe.dsc.temperature.enabled = TRUE;
    pipe.dsc.temperature.coeffs[0] = 1.73f;
    pipe.dsc.temperature.coeffs[1] = 1.0f;
    pipe.dsc.temperature.coeffs[2] = 2.39f;
    for(int j = 0; j < 2; j++)
    {
      float *scharr = dt_masks_calc_scharr_mask(&pipe, rgb, w, h, j);
      if(!write_mask(file, scharr, n)) return 3;
      pipe.scharr.data = scharr;
      pipe.scharr.roi = roi;
      const float level[] = { 0.54375f, -0.3175f };
      const float threshold = 0.005f * (j == 0 ? level[j] * level[j] : 1.0f - sqrtf(fabsf(level[j])));
      dt_masks_calc_detail_blend(scharr, tmp, n, threshold, j == 0);
      if(!write_mask(file, tmp, n)) return 3;
      float *detail = dt_masks_calc_detail_mask(&b, threshold, j == 0);
      if(!write_mask(file, detail, n)) return 3;
      dt_free_align(detail);
      dt_free_align(scharr);
    }
    pipe.scharr.data = NULL;
    g_hash_table_insert(a.raster_masks, GINT_TO_POINTER(19), mask);
    const float brightness[] = { 0.0f, 0.435f, -0.742f, 1.0f, -1.0f, 0.0f, 0.93f };
    const float opacity[] = { 77.17f, 59.3f, 92.7f, 100.0f, 100.0f, 0.01f, 0.009f };
    for(int j = 0; j < 7; j++)
    {
      params.opacity = opacity[j];
      params.brightness = brightness[j];
      params.contrast = j & 1 ? -0.667f : 0.213f;
      params.raster_mask_invert = j == 0 || j == 2;
      params.blur_radius = j == 1 ? 2.375f : 0.0f;
      sink.raster_mask.sink.id = j == 6 ? 20 : 19;
      memcpy(tmp, input, n * sizeof(*input));
      dt_develop_blend_process(&sink, &b, input, tmp, &roi, &roi);
      GHashTableIter iter;
      gpointer key, value;
      g_hash_table_iter_init(&iter, b.raster_masks);
      if(!g_hash_table_iter_next(&iter, &key, &value) || !write_mask(file, value, n)) return 3;
      g_hash_table_remove_all(b.raster_masks);
    }
    params.blend_cst = DEVELOP_BLEND_CS_RGB_DISPLAY;
    params.blend_mode = DEVELOP_BLEND_NORMAL2;
    params.opacity = 54.375f;
    params.contrast = 0.137f;
    params.brightness = -0.215f;
    params.blur_radius = 2.375f;
    params.feathering_radius = 1.85f;
    params.raster_mask_invert = FALSE;
    sink.raster_mask.sink.id = 19;
    b.colors = 4;
    const dt_iop_roi_t guide_roi = { .x = -1, .y = -1, .width = w + 2, .height = h + 2, .scale = roi.scale };
    float *wide = dt_alloc_align_float((size_t)(w + 2) * (h + 2) * 4);
    float *color_out = dt_alloc_align_float(n * 4);
    memset(wide, 0, (size_t)(w + 2) * (h + 2) * 4 * sizeof(float));
    for(int y = 0; y < h; y++)
      memcpy(wide + ((size_t)(y + 1) * (w + 2) + 1) * 4, rgb + (size_t)y * w * 4, (size_t)w * 4 * sizeof(float));
    const dt_develop_mask_feathering_guide_t guides[] = {
      DEVELOP_MASK_GUIDE_IN_BEFORE_BLUR, DEVELOP_MASK_GUIDE_OUT_BEFORE_BLUR,
      DEVELOP_MASK_GUIDE_IN_AFTER_BLUR, DEVELOP_MASK_GUIDE_OUT_AFTER_BLUR
    };
    for(int j = 0; j < 4; j++)
    {
      for(size_t k = 0; k < n * 4; k++) color_out[k] = 1.0f - rgb[k];
      params.feathering_guide = guides[j];
      params.feather_version = j & 1;
      dt_develop_blend_process(&sink, &b, wide, color_out, &guide_roi, &roi);
      GHashTableIter iter;
      gpointer key, value;
      g_hash_table_iter_init(&iter, b.raster_masks);
      if(!g_hash_table_iter_next(&iter, &key, &value) || !write_mask(file, value, n)) return 3;
      g_hash_table_remove_all(b.raster_masks);
    }
    dt_free_align(wide);
    dt_free_align(color_out);
    params.blend_cst = DEVELOP_BLEND_CS_RAW;
    params.feathering_radius = 0.0f;
    b.colors = 1;
    g_hash_table_remove_all(a.raster_masks);
    dt_free_align(input);
    dt_free_align(rgb);
    dt_free_align(tmp);
    dt_free_align(mask);
  }
  g_hash_table_destroy(a.raster_masks);
  g_hash_table_destroy(b.raster_masks);
  return fclose(file) != 0;
}
