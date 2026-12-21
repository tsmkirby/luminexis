/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "develop/blend.h"
#include <stdint.h>
#include <stdio.h>

static int write_case(FILE *file, const dt_develop_blend_params_t *params)
{
  DT_ALIGNED_ARRAY float prepared[16 * 6];
  dt_develop_blendif_process_parameters(prepared, params);
  return fwrite(&params->blendif, sizeof(uint32_t), 1, file) != 1
      || fwrite(params->blendif_parameters, sizeof(float), 64, file) != 64
      || fwrite(params->blendif_boost_factors, sizeof(float), 16, file) != 16
      || fwrite(prepared, sizeof(float), 96, file) != 96;
}

int main(int argc, char **argv)
{
  if(argc != 2) return 2;
  FILE *file = fopen(argv[1], "wb");
  if(!file) return 2;
  const dt_develop_blend_colorspace_t spaces[] = {
    DEVELOP_BLEND_CS_RGB_SCENE, DEVELOP_BLEND_CS_RGB_DISPLAY, DEVELOP_BLEND_CS_LAB
  };
  const uint32_t flags[] = { 0, 0xffff, 0x5555, 0xaaaa, 0x1234ffff, 0xffff0000 };
  const float grid[][4] = {
    { 0.0f, 0.0f, 1.0f, 1.0f },
    { -0.5f, -0.0f, 0.7f, 0.8f },
    { 0.0f, 0x1p-149f, 0.99999994f, 1.0f },
    { 0.1f, 0.1009999f, 0.75f, 0.7510001f },
    { 0.15f, 0.3f, 1.0f, 1.1f },
    { 0.5f, 0.5f, 0.5f, 0.5f },
    { 0.00001f, 0.72f, 0.78f, 0.9901f }
  };
  const uint32_t shapes = sizeof(grid) / sizeof(*grid);
  const uint32_t flag_count = sizeof(flags) / sizeof(*flags);
  const uint32_t cases = 1 + shapes * flag_count;
  if(fwrite(&cases, sizeof(uint32_t), 1, file) != 1) return 2;
  for(size_t space = 0; space < sizeof(spaces) / sizeof(*spaces); ++space)
  {
    dt_develop_blend_params_t params;
    dt_develop_blend_init_blend_parameters(&params, spaces[space]);
    if(write_case(file, &params)) return 2;
    for(size_t shape = 0; shape < shapes; ++shape)
      for(size_t mask = 0; mask < flag_count; ++mask)
      {
        params.blendif = flags[mask];
        for(size_t channel = 0; channel < 16; ++channel)
        {
          const float *points = grid[(shape + channel) % shapes];
          for(size_t i = 0; i < 4; ++i)
            params.blendif_parameters[channel * 4 + i] = points[i];
          params.blendif_boost_factors[channel] = (channel - 8.0f) * 0.4375f;
        }
        if(write_case(file, &params)) return 2;
      }
  }
  return fclose(file) ? 2 : 0;
}
