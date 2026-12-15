/* Adjustment LUTs from `colorequal.c` `commit_params` (`:1803-1822`).
   Compiled with the s4 Release flags, OpenMP included. The radial-basis
   solve has to be inlined into this function: outlining it changes the
   normal-equation association and the LUT by a few ulps. Node values and
   `hue_shift` stay runtime loads, which is how the module sees them. */

#include <math.h>
#include <string.h>
#include "choleski.h"

/* Travels with this object so dependents delay-load libgomp. */
__attribute__((section(".drectve"), used))
static const char lx_delay_gomp[] = " -DELAYLOAD:libgomp-1.dll -defaultlib:delayimp ";

#define NODES 8
#define LUT_ELEM 512
#ifndef M_PI_F
#define M_PI_F 3.14159265358979323846f
#endif
#define DT_ALIGNED_ARRAY __attribute__((aligned(64)))
#define ANGLE_SHIFT +20.f

static inline float deg2radf(const float deg) { return deg * M_PI_F / 180.f; }
static inline float _conventional_hue_deg_to_ucs_rad(const float angle)
{
  return deg2radf(angle + ANGLE_SHIFT);
}
static inline float _get_hue_node(const int k, const float hue_shift)
{
  return _conventional_hue_deg_to_ucs_rad(((float)k) * 360.f / ((float)NODES) + hue_shift);
}
static inline float _cosine_coeffs(const float l, const float c) { return expf(-l * l / c); }

static inline void _periodic_RBF_interpolate(float nodes[NODES], const float smoothing,
                                             float *const LUT, const float hue_shift, const int clip)
{
  const int m = (int)ceilf(3.f * sqrtf(smoothing));
  float DT_ALIGNED_ARRAY A[NODES][NODES] = { { 0.f } };
  for(int i = 0; i < NODES; i++)
    for(int j = 0; j < NODES; j++)
    {
      for(int l = 0; l < m; l++)
        A[i][j] += _cosine_coeffs(l, smoothing)
                   * cosf(((float)l)
                          * fabsf(_get_hue_node(i, hue_shift) - _get_hue_node(j, hue_shift)));
      A[i][j] = expf(A[i][j]);
    }
  pseudo_solve((float *)A, nodes, NODES, NODES, TRUE);
  for(int i = 0; i < LUT_ELEM; i++)
  {
    const float hue = deg2radf((float)i * 360.0f / (float)LUT_ELEM) - M_PI_F;
    LUT[i] = 0.f;
    for(int k = 0; k < NODES; k++)
    {
      float result = 0;
      for(int l = 0; l < m; l++)
        result += _cosine_coeffs(l, smoothing)
                  * cosf(((float)l) * fabsf(hue - _get_hue_node(k, hue_shift)));
      LUT[i] += nodes[k] * expf(result);
    }
    if(clip) LUT[i] = fmaxf(0.f, LUT[i]);
  }
}

/* Field order is the Rust `#[repr(C)]` block passed from `commit_params`. */
typedef struct lx_rbf_inputs {
  float saturation[NODES];
  float hue[NODES];
  float brightness[NODES];
  float hue_shift;
  float smoothing_hue;
} lx_rbf_inputs;

void lx_colorequal_luts(const lx_rbf_inputs *p, float *lut_sat, float *lut_hue, float *lut_bright)
{
  float DT_ALIGNED_ARRAY sat[NODES];
  float DT_ALIGNED_ARRAY hue[NODES];
  float DT_ALIGNED_ARRAY bright[NODES];
  memcpy(sat, p->saturation, sizeof(sat));
  memcpy(hue, p->hue, sizeof(hue));
  memcpy(bright, p->brightness, sizeof(bright));
  for(int i = 0; i < NODES; i++) hue[i] = deg2radf(hue[i]);

  _periodic_RBF_interpolate(sat, M_PI_F, lut_sat, p->hue_shift, TRUE);
  _periodic_RBF_interpolate(hue, 1.f / p->smoothing_hue * M_PI_F, lut_hue, p->hue_shift, FALSE);
  _periodic_RBF_interpolate(bright, M_PI_F, lut_bright, p->hue_shift, TRUE);
}
