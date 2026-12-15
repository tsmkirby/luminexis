/* probe: which shipped common/ units can be included into one tap TU? */
#include "common/gaussian.c"
#include "common/bilateral.c"
#include "common/locallaplacian.c"
#include "common/eaw.c"

__declspec(dllexport) int p448_probe(float sigma, int order, float *out)
{
  float a0, a1, a2, a3, b1, b2, coefp, coefn;
  _compute_gauss_params(sigma, (dt_gaussian_order_t)order, &a0, &a1, &a2, &a3, &b1, &b2, &coefp, &coefn);
  out[0] = a0; out[1] = a1; out[2] = a2; out[3] = a3;
  out[4] = b1; out[5] = b2; out[6] = coefp; out[7] = coefn;
  return (int)dt_get_num_threads();
}
