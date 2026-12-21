/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "develop/blend.h"
#include "develop/imageop.h"
#include "common/iop_order.h"
#include "common/iop_profile.h"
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

static dt_colorspaces_color_profile_type_t profile_type = DT_COLORSPACE_LIN_REC2020;
static char profile_filename[] = "";

static void *work_profile_field(const void *params, const char *name)
{
  if(!strcmp(name, "type_work")) return &profile_type;
  if(!strcmp(name, "filename_work")) return profile_filename;
  return NULL;
}

static int capture_masks(FILE *file, dt_dev_pixelpipe_iop_t *piece, const float *a, const float *b,
                             const dt_iop_roi_t *ri, const dt_iop_roi_t *ro, const float *form, float *mask, unsigned space)
{
  dt_develop_blend_params_t *params = piece->blendop_data;
  const unsigned lab_channels[] = { 0, 1, 2, 4, 5, 6, 8, 9, 12, 13 };
  const unsigned rgb_channels[] = { 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14 };
  const unsigned *channels = space == 2 ? lab_channels : rgb_channels;
  const size_t channel_count = space == 2 ? G_N_ELEMENTS(lab_channels) : G_N_ELEMENTS(rgb_channels);
  const unsigned all = space == 2 ? DEVELOP_BLENDIF_Lab_MASK : DEVELOP_BLENDIF_RGB_MASK;
  const size_t samples = (size_t)ro->width * ro->height;
  // Single channels, mixed polarities and whole-span cancellation.
  const unsigned test_count = channel_count + (space == 2 ? 4 : 5);
  for(unsigned test = 0; test < test_count; ++test)
    for(unsigned polarity = 0; polarity < 2; ++polarity)
      for(unsigned combine = 0; combine < 4; ++combine)
      {
        for(unsigned i = 0; i < 16; ++i)
        {
          const float shift = 0.03125f * (i % 3);
          float range[] = { 0.125f + shift, 0.375f, 0.625f, 0.875f - shift };
          if(test == channel_count + 4)
          {
            range[0] = 0.0f;
            range[1] = 0.0625f;
            range[2] = 0.125f;
            range[3] = 1.0f;
          }
          memcpy(params->blendif_parameters + 4 * i, range, sizeof(range));
        }
        const unsigned active = test < channel_count ? 1u << channels[test]
                              : (test == channel_count || test == channel_count + 4) ? all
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
        if(space == 2) dt_develop_blendif_lab_make_mask(piece, a, b, ri, ro, mask);
        else if(space == 1) dt_develop_blendif_rgb_hsl_make_mask(piece, a, b, ri, ro, mask);
        else dt_develop_blendif_rgb_jzczhz_make_mask(piece, a, b, ri, ro, mask);
        write_bytes(file, flags, sizeof(flags));
        write_bytes(file, &params->opacity, sizeof(float));
        write_bytes(file, params->blendif_parameters, sizeof(params->blendif_parameters));
        write_bytes(file, mask, samples * sizeof(float));
      }
  return test_count * 2 * 4;
}

int main(int argc, char **argv)
{
  if(argc < 4 || argc > 6) return 2;
  const int mask_capture = argc >= 5 && (!strcmp(argv[4], "lab-mask") || !strcmp(argv[4], "rgb-mask"));
  const int preview_capture = argc >= 5 && !strcmp(argv[4], "preview");
  const uint32_t profile_kind = argc == 6 ? atoi(argv[5]) : 0;
  if((argc >= 5 && !mask_capture && !preview_capture) || profile_kind > 3) return 2;
  const int workers = atoi(argv[1]);
  const unsigned space = atoi(argv[2]);
  const blend_fn blend[] = {
    dt_develop_blendif_rgb_jzczhz_blend,
    dt_develop_blendif_rgb_hsl_blend,
    dt_develop_blendif_lab_blend
  };
  if((workers != 1 && workers != 8) || space >= sizeof(blend) / sizeof(*blend) || (profile_kind && space == 2) || (profile_kind == 3 && (space != 0 || !mask_capture))) return 2;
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
  dt_iop_module_t module = { .dev = &dev, .iop_order = 2, .op = "fixture" };
  dt_dev_pixelpipe_t pipe = { 0 };
  dt_develop_blend_params_t params = { 0 };
  dt_dev_pixelpipe_iop_t piece = {
    .pipe = &pipe, .module = &module, .blendop_data = &params, .colors = 4
  };
  dt_iop_order_iccprofile_info_t profile = { .type = profile_type, .lutsize = 8 };
  const float matrix[3][3] = {
    { 0.6734772f, 0.1656647f, 0.1250458f },
    { 0.2790375f, 0.6753387f, 0.0456085f },
    { -0.0019379f, 0.0299835f, 0.7971649f }
  };
  float lut[3][8] DT_ALIGNED_ARRAY = {
    { 0.01f, 0.02f, 0.06f, 0.14f, 0.28f, 0.46f, 0.70f, 1.0f },
    { -1.0f },
    { 0.0f, 0.03f, 0.07f, 0.16f, 0.29f, 0.48f, 0.73f, 1.0f }
  };
  const float coeff[3][3] = { { 0.75f, 1.5f, 1.75f }, { 0.0f }, { 1.0f, 1.0f, 2.0f } };
  profile.nonlinearlut = profile_kind == 2 ? 2 : 0;
  for(unsigned c = 0; c < 3; ++c)
  {
    memcpy(profile.matrix_in[c], matrix[c], sizeof(matrix[c]));
    profile.lut_in[c] = lut[c];
    memcpy(profile.unbounded_coeffs_in[c], coeff[c], sizeof(coeff[c]));
  }
  dt_iop_module_so_t colorin_so = { .op = "colorin", .get_p = work_profile_field };
  dt_iop_module_t colorin_module = { .op = "colorin", .so = &colorin_so };
  GList so_node = { .data = &colorin_so }, module_node = { .data = &colorin_module };
  GList profile_node = { .data = &profile };
  dt_colorspaces_color_profile_t srgb = { .type = DT_COLORSPACE_SRGB };
  dt_colorspaces_color_profile_t lab = { .type = DT_COLORSPACE_LAB };
  GList lab_node = { .data = &lab };
  GList srgb_node = { .data = &srgb, .next = &lab_node };
  lab_node.prev = &srgb_node;
  dt_colorspaces_t colorspaces = { .profiles = &srgb_node };
  if(profile_kind == 3)
  {
    // Force the matrix-less branch while using simple offscreen LittleCMS profiles.
    profile.type = DT_COLORSPACE_SRGB;
    dt_mark_colormatrix_invalid(&profile.matrix_in[0][0]);
    srgb.profile = cmsCreate_sRGBProfile();
    lab.profile = cmsCreateLab4Profile(NULL);
    if(!srgb.profile || !lab.profile) return 2;
    darktable.color_profiles = &colorspaces;
  }
  if(profile_kind)
  {
    pipe.work_profile_info = &profile;
    dev.allprofile_info = &profile_node;
    dev.iop = &module_node;
    darktable.iop = &so_node;
  }

  params.blend_cst = space == 2 ? DEVELOP_BLEND_CS_LAB
                   : space == 1 ? DEVELOP_BLEND_CS_RGB_DISPLAY : DEVELOP_BLEND_CS_RGB_SCENE;
  for(int lane = 0; lane < 16; ++lane)
  {
    const int jzcz = lane == 8 || lane == 9 || lane == 12 || lane == 13;
    params.blendif_boost_factors[lane] = space == 0 && mask_capture && jzcz
                                        ? -6.64385619f : (lane - 7) * 0.3125f;
  }
  const uint32_t widths[] = { 1, 2, 3, 4, 5, 7, 8, 9, 17, 67, 256 };
  const float exposures[] = { 0.0f, -2.5f, 1.75f };
  const uint32_t header[] = { space, sizeof(widths) / sizeof(*widths) };
  const int extended = (mask_capture && space != 2) || preview_capture;
  write_bytes(file, extended ? "LXC3" : mask_capture ? "LXM1" : "LXC2", 4);
  write_bytes(file, header, sizeof(header));
  if(extended)
  {
    const uint32_t fixture[] = { mask_capture, profile_kind };
    write_bytes(file, fixture, sizeof(fixture));
    if(profile_kind)
    {
      write_bytes(file, matrix, sizeof(matrix));
      write_bytes(file, lut, sizeof(lut));
      write_bytes(file, coeff, sizeof(coeff));
    }
  }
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
    if(mask_capture && space != 2 && width >= 17)
    {
      // Direct R/G/B each straddle all four prepared breakpoints in the crop.
      for(unsigned c = 1; c < 4; ++c)
        for(unsigned destination = 0; destination < 2; ++destination)
        {
          const unsigned slot = c + 4 * destination;
          const float shift = 0.03125f * (slot % 3);
          const float range[] = { 0.125f + shift, 0.375f, 0.625f, 0.875f - shift };
          float *row = destination ? b : a + 4 * (y * iw + x);
          for(unsigned point = 0; point < 4; ++point)
          {
            const float value = range[point] * exp2f(params.blendif_boost_factors[slot]);
            row[4 * (3 * point) + c - 1] = nextafterf(value, -INFINITY);
            row[4 * (3 * point + 1) + c - 1] = value;
            row[4 * (3 * point + 2) + c - 1] = nextafterf(value, INFINITY);
          }
        }
    }
    static const float weights[] = { -0.0f, 0.0f, 0x1p-149f, 0.25f, 0.5f, 1.0f };
    for(size_t i = 0; i < count; ++i)
      mask[i] = i % 17 < 6 ? weights[i % 17] : unit_sample();

    const uint32_t arithmetic_cases = preview_capture ? 0 : 512 * (space == 0 ? 3 : 1);
    const uint32_t cases = mask_capture ? (space == 2 ? 112 : 152)
                         : preview_capture ? 33 * 2 : arithmetic_cases + 34 * 2;
    const uint32_t dims[] = { width, height, x, y, iw, ih, cases };
    write_bytes(file, dims, sizeof(dims));
    write_bytes(file, a, input_count * 4 * sizeof(float));
    write_bytes(file, b, count * 4 * sizeof(float));
    write_bytes(file, mask, count * sizeof(float));
    if(mask_capture)
    {
      if(capture_masks(file, &piece, a, b, &ri, &ro, mask, out, space) != cases) return 2;
    }
    for(uint32_t i = 0; !mask_capture && i < cases; ++i)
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
        const uint32_t display = i - arithmetic_cases + (preview_capture ? 2 : 0);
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
  if(profile_kind == 3)
  {
    cmsCloseProfile(lab.profile);
    cmsCloseProfile(srgb.profile);
  }
  return fclose(file) ? 2 : 0;
}
