/* Stage taps for channelmixerrgb.
   The pixel body is the module's _loop_switch. gcc 16.2.0 Rev7 does not reproduce
   the shipped Rev4 object's fast-math vectorisation, so this file is built as
   strict f32 (see build_taps.sh) with the parentheses the Rev4 disassembly emits.
   Darktable headers are included read-only. */
#include "common/chromatic_adaptation.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define INVERSE_SQRT_3 0.5773502691896258f

typedef enum dt_iop_channelmixer_rgb_version_t
{
  CHANNELMIXERRGB_V_1 = 0,
  CHANNELMIXERRGB_V_2 = 1,
  CHANNELMIXERRGB_V_3 = 2
} dt_iop_channelmixer_rgb_version_t;

/* The shipped object is gcc 16.2.0 Rev4. This gcc is Rev7, and the module pragma
   makes it reassociate differently, so the taps are compiled as strict f32 with
   the parenthesisation the Rev4 object actually emits. */

/* Parentheses are the Rev4 object's, not the source text's. */
static inline void _gamut_mapping(const dt_aligned_pixel_t input,
                                  const float compression,
                                  const gboolean clip,
                                  dt_aligned_pixel_t output)
{
  const float sum = (input[0] + input[1]) + input[2];
  const float Y = input[1];
  const float x = sum > 0.0f ? input[0] / sum : D50xyY.x;
  const float y = sum > 0.0f ? input[1] / sum : D50xyY.y;

  const float den_uv = (-2.0f * x + 12.0f * y) + 3.0f;
  float u = 4.0f * x / den_uv;
  float v = 9.0f * y / den_uv;

  const float D50u = 0.20915914598542354f;
  const float D50v = 0.488075320769787f;
  const float du = D50u - u;
  const float dv = D50v - v;
  const float Delta = (du * du + dv * dv) * Y;
  const float correction = (compression == 0.0f) ? 0.0f : powf(Delta, compression);

  const float tmp_u = correction * du + u;
  const float tmp_v = correction * dv + v;
  u = (u > D50u) ? fmaxf(tmp_u, D50u) : fminf(tmp_u, D50u);
  v = (v > D50v) ? fmaxf(tmp_v, D50v) : fminf(tmp_v, D50v);

  const float den_xy = (6.0f * u + 12.0f) - 16.0f * v;
  float ox = (9.0f * u) / den_xy;
  float oy = (4.0f * v) / den_xy;
  if(clip)
  {
    ox = fmaxf(ox, 0.0f);
    oy = fmaxf(oy, 0.0f);
  }
  oy = fmaxf(oy, NORM_MIN);
  const float scale = ox + oy;
  if(scale >= 1.0f)
  {
    ox /= scale;
    oy /= scale;
  }
  output[0] = (ox * Y) / oy;
  output[1] = Y;
  output[2] = ((1.0f - (ox + oy)) * Y) / oy;
  output[3] = 0.0f;
}


static inline float dot_dll(const float *a, const float *b)
{
  const float p0 = a[0] * b[0];
  const float p1 = a[1] * b[1];
  const float p2 = a[2] * b[2];
  return (p2 + p0) + p1;
}

static inline float sumsq_bgr(const float *v)
{
  return (v[2] * v[2] + v[1] * v[1]) + v[0] * v[0];
}

static inline float sumsq_comp(const float *v)
{
  return v[2] * v[2] + (v[1] * v[1] + v[0] * v[0]);
}

static inline void _luma_chroma(const dt_aligned_pixel_t input,
                                const dt_aligned_pixel_t saturation,
                                const dt_aligned_pixel_t lightness,
                                dt_aligned_pixel_t output,
                                const dt_iop_channelmixer_rgb_version_t version)
{
  const float one_third = 1.0f / 3.0f;
  const float sqrt3 = 1.0f / INVERSE_SQRT_3;
  float norm = fmaxf(sqrtf(sumsq_bgr(input)), NORM_MIN);
  const float avg = fmaxf(((input[1] + input[2]) + input[0]) * one_third, NORM_MIN);

  if(norm > 0.f && avg > 0.f)
  {
    const float mix = dot_dll(input, lightness);
    if(version == CHANNELMIXERRGB_V_3)
    {
      const float scale = sqrt3 / norm;
      for(int c = 0; c < 3; c++) output[c] = input[c] * scale;
      norm *= INVERSE_SQRT_3;
    }
    else
    {
      const float inv = 1.0f / norm;
      for(int c = 0; c < 3; c++) output[c] = input[c] * inv;
    }

    float coeff_ratio;
    if(version == CHANNELMIXERRGB_V_1)
    {
      coeff_ratio = 0.f;
      for(int c = 0; c < 3; c++)
      {
        const float d = 1.0f - output[c];
        coeff_ratio += (d * d) * saturation[c];
      }
    }
    else
      coeff_ratio = dot_dll(output, saturation) * one_third;

    for(int c = 0; c < 3; c++)
    {
      const float min_ratio = (output[c] < 0.0f) ? output[c] : 0.0f;
      const float output_inverse = 1.0f - output[c];
      output[c] = fmaxf(output_inverse * coeff_ratio + output[c], min_ratio);
    }

    if(version == CHANNELMIXERRGB_V_3)
    {
      const float euc = fmaxf(sqrtf(sumsq_comp(output)), NORM_MIN);
      norm = (norm * sqrt3) / euc;
    }
    norm *= fmaxf(1.f + mix / avg, 0.f);
    for(int c = 0; c < 3; c++) output[c] *= norm;
    output[3] = input[3];
  }
  else
  {
    for(int c = 0; c < 4; c++) output[c] = input[c];
  }
}

__attribute__((noinline, optimize("no-tree-loop-vectorize")))
static void _loop_switch(const float *const restrict in,
                                float *const restrict out,
                                float *const restrict tap_adapt,
                                float *const restrict tap_mix,
                                float *const restrict tap_gamut,
                                float *const restrict tap_luma,
                                const size_t width,
                                const size_t height,
                                const size_t ch,
                                const dt_colormatrix_t XYZ_to_RGB,
                                const dt_colormatrix_t RGB_to_XYZ,
                                const dt_colormatrix_t MIX,
                                const dt_aligned_pixel_t illuminant,
                                const dt_aligned_pixel_t saturation,
                                const dt_aligned_pixel_t lightness,
                                const dt_aligned_pixel_t grey,
                                const float p,
                                const float gamut,
                                const gboolean clip,
                                const gboolean apply_grey,
                                const dt_adaptation_t kind,
                                const dt_iop_channelmixer_rgb_version_t version)
{
  dt_colormatrix_t RGB_to_LMS = { { 0.0f, 0.0f, 0.0f, 0.0f } };
  dt_colormatrix_t MIX_to_XYZ = { { 0.0f, 0.0f, 0.0f, 0.0f } };
  switch (kind)
  {
    case DT_ADAPTATION_FULL_BRADFORD:
    case DT_ADAPTATION_LINEAR_BRADFORD:
      make_RGB_to_Bradford_LMS(RGB_to_XYZ, RGB_to_LMS);
      make_Bradford_LMS_to_XYZ(MIX, MIX_to_XYZ);
      break;
    case DT_ADAPTATION_CAT16:
      make_RGB_to_CAT16_LMS(RGB_to_XYZ, RGB_to_LMS);
      make_CAT16_LMS_to_XYZ(MIX, MIX_to_XYZ);
      break;
    case DT_ADAPTATION_XYZ:
      dt_colormatrix_copy(RGB_to_LMS, RGB_to_XYZ);
      dt_colormatrix_copy(MIX_to_XYZ, MIX);
      break;
    case DT_ADAPTATION_RGB:
    case DT_ADAPTATION_LAST:
    default:
      // RGB_to_LMS not applied, since we are not adapting WB
      dt_colormatrix_mul(MIX_to_XYZ, RGB_to_XYZ, MIX);
      break;
  }
  const float minval = clip ? 0.0f : -FLT_MAX;
  const dt_aligned_pixel_t min_value = { minval, minval, minval, minval };

  dt_colormatrix_t RGB_to_XYZ_trans;
  dt_colormatrix_transpose(RGB_to_XYZ_trans, RGB_to_XYZ);
  dt_colormatrix_t RGB_to_LMS_trans;
  dt_colormatrix_transpose(RGB_to_LMS_trans, RGB_to_LMS);
  dt_colormatrix_t MIX_to_XYZ_trans;
  dt_colormatrix_transpose(MIX_to_XYZ_trans, MIX_to_XYZ);
  dt_colormatrix_t XYZ_to_RGB_trans;
  dt_colormatrix_transpose(XYZ_to_RGB_trans, XYZ_to_RGB);

  for(size_t k = 0; k < height * width * 4; k += 4)
  {
    // intermediate temp buffers
    dt_aligned_pixel_t temp_one;
    dt_aligned_pixel_t temp_two;

    dt_vector_max_nan(temp_two, &in[k], min_value);

    /* WE START IN PIPELINE RGB */

    switch(kind)
    {
      case DT_ADAPTATION_FULL_BRADFORD:
      {
        // Convert from RGB to XYZ
        dt_apply_transposed_color_matrix(temp_two, RGB_to_XYZ_trans, temp_one);
        const float Y = temp_one[1];

        // Convert to LMS
        convert_XYZ_to_bradford_LMS(temp_one, temp_two);
        // Do white balance
        downscale_vector(temp_two, Y);
        bradford_adapt_D50(temp_two, illuminant, p, TRUE, temp_one);
        upscale_vector(temp_one, Y);
        copy_pixel(temp_two, temp_one);
        break;
      }
      case DT_ADAPTATION_LINEAR_BRADFORD:
      {
        // Convert from RGB to XYZ to LMS
        dt_apply_transposed_color_matrix(temp_two, RGB_to_LMS_trans, temp_one);

        // Do white balance
        bradford_adapt_D50(temp_one, illuminant, p, FALSE, temp_two);
        break;
      }
      case DT_ADAPTATION_CAT16:
      {
        // Convert from RGB to XYZ
        dt_apply_transposed_color_matrix(temp_two, RGB_to_LMS_trans, temp_one);

        // Do white balance
        // force full-adaptation
        CAT16_adapt_D50(temp_one, illuminant, 1.0f, TRUE, temp_two);
        break;
      }
      case DT_ADAPTATION_XYZ:
      {
        // Convert from RGB to XYZ
        dt_apply_transposed_color_matrix(temp_two, RGB_to_XYZ_trans, temp_one);

        // Do white balance in XYZ
        XYZ_adapt_D50(temp_one, illuminant, temp_two);
        break;
      }
      case DT_ADAPTATION_RGB:
      case DT_ADAPTATION_LAST:
      default:
      {
        // No white balance.
        for_four_channels(c)
          temp_one[c] = 0.0f; //keep compiler happy by ensuring that always initialized
      }
    }
    if(tap_adapt) copy_pixel(tap_adapt + k, temp_two);

    // Compute the 3D mix - this is a rotation + homothety of the vector base
    dt_apply_transposed_color_matrix(temp_two, MIX_to_XYZ_trans, temp_one);

    /* FROM HERE WE ARE MANDATORILY IN XYZ - DATA IS IN temp_one */

    // Gamut mapping happens in XYZ space no matter what, only 0->1 values are defined
    // for this
    if(clip)
      dt_vector_clipneg_nan(temp_one);
    if(tap_mix) copy_pixel(tap_mix + k, temp_one);
    _gamut_mapping(temp_one, gamut, clip, temp_two);
    if(tap_gamut) copy_pixel(tap_gamut + k, temp_two);

    // convert to LMS, XYZ or pipeline RGB
    switch(kind)
    {
      case DT_ADAPTATION_FULL_BRADFORD:
      case DT_ADAPTATION_LINEAR_BRADFORD:
      case DT_ADAPTATION_CAT16:
      case DT_ADAPTATION_XYZ:
      {
        convert_any_XYZ_to_LMS(temp_two, temp_one, kind);
        break;
      }
      case DT_ADAPTATION_RGB:
      case DT_ADAPTATION_LAST:
      default:
      {
        // Convert from XYZ to RGB
        dt_apply_transposed_color_matrix(temp_two, XYZ_to_RGB_trans, temp_one);
        break;
      }
    }

    /* FROM HERE WE ARE IN LMS, XYZ OR PIPELINE RGB depending on user
       param - DATA IS IN temp_one */

    // Clip in LMS
    if(clip)
      dt_vector_clipneg_nan(temp_one);

    // Apply lightness / saturation adjustment
    _luma_chroma(temp_one, saturation, lightness, temp_two, version);

    // Clip in LMS
    if(clip)
      dt_vector_clipneg_nan(temp_two);
    if(tap_luma) copy_pixel(tap_luma + k, temp_two);

    // Save
    if(apply_grey)
    {
      // Turn LMS, XYZ or pipeline RGB into monochrome
      const float grey_mix = fmaxf(dot_dll(temp_two, grey), 0.0f);
      temp_two[0] = temp_two[1] = temp_two[2] = grey_mix;
    }
    else
    {
      // Convert back to XYZ
      switch(kind)
      {
        case DT_ADAPTATION_FULL_BRADFORD:
        case DT_ADAPTATION_LINEAR_BRADFORD:
        case DT_ADAPTATION_CAT16:
        case DT_ADAPTATION_XYZ:
        {
          convert_any_LMS_to_XYZ(temp_two, temp_one, kind);
          break;
        }
        case DT_ADAPTATION_RGB:
        case DT_ADAPTATION_LAST:
        default:
        {
          // Convert from RBG to XYZ
          dt_apply_transposed_color_matrix(temp_two, RGB_to_XYZ_trans, temp_one);
          break;
        }
      }

      /* FROM HERE WE ARE MANDATORILY IN XYZ - DATA IS IN temp_one */

      // Clip in XYZ
      if(clip)
        dt_vector_clipneg_nan(temp_one);

      // Convert back to RGB
      /* Final XYZ→RGB only: a + (b + c), not the forward (b + a) + c. */
      for(int r = 0; r < 4; r++)
      {
        const float a = XYZ_to_RGB_trans[0][r] * temp_one[0];
        const float b = XYZ_to_RGB_trans[1][r] * temp_one[1];
        const float c = XYZ_to_RGB_trans[2][r] * temp_one[2];
        temp_two[r] = a + (b + c);
      }

      if(clip)
        dt_vector_clipneg_nan(temp_two);
    }

    temp_two[3] = in[k + 3]; // alpha mask
    copy_pixel(&out[k], temp_two);
  }
}

__declspec(dllexport) int cmrgb_taps(const float *in, float *out,
                                     float *tap_adapt, float *tap_mix,
                                     float *tap_gamut, float *tap_luma,
                                     size_t npx,
                                     const float *xyz_to_rgb, const float *rgb_to_xyz,
                                     const float *mix,
                                     const float *illuminant, const float *saturation,
                                     const float *lightness, const float *grey,
                                     float p, float gamut, int clip, int apply_grey,
                                     int kind, int version)
{
  if(!in || !out || npx == 0) return -1;
  /* Locals carry the alignment the vectorised loads assume. */
  dt_colormatrix_t m_out, m_in, m_mix;
  dt_aligned_pixel_t ill, sat, lig, gry;
  memcpy(m_out, xyz_to_rgb, sizeof(m_out));
  memcpy(m_in, rgb_to_xyz, sizeof(m_in));
  memcpy(m_mix, mix, sizeof(m_mix));
  memcpy(ill, illuminant, sizeof(ill));
  memcpy(sat, saturation, sizeof(sat));
  memcpy(lig, lightness, sizeof(lig));
  memcpy(gry, grey, sizeof(gry));
  _loop_switch(in, out, tap_adapt, tap_mix, tap_gamut, tap_luma,
               npx, 1, 4,
               m_out, m_in, m_mix,
               ill, sat, lig, gry,
               p, gamut, clip ? 1 : 0, apply_grey ? 1 : 0,
               (dt_adaptation_t)kind,
               (dt_iop_channelmixer_rgb_version_t)version);
  return 0;
}
