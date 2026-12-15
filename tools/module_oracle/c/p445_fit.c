/* P4-45: `dt_iop_estimate_exp` over the captured sRGB shaper, in the shipped flags.

   The re-captured `builtins-t1i0.json` records the *real* `unbounded_coeffs`, so the
   fit has an oracle for the first time: coeff[2] is `0x3ee1ae78`, which is neither the
   reciprocal reading P4-41 measured (`0x3ee1ae7a`) nor its division (`0x3ee1ae79`).

   This builds the source's own `dt_iop_estimate_exp` (imageop_math.h:98-128, verbatim)
   with the s4 command line and prints the three coefficients for every built-in shaper
   the fixtures carry, so the port can be transcribed against real bits.

   usage: p445_fit <lut.f32> */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CLAMPS(A, L, H) ((A) > (L) ? ((A) < (H) ? (A) : (H)) : (L))

static float _lerp_u_lut(const float *lut, const float v)
{
  const int n = 0x10000;
  const float ft = CLAMPS(v * (n - 1), 0, n - 1);
  const int t = ft < n - 2 ? ft : n - 2;
  const float f = ft - t;
  return lut[t] * (1.0f - f) + lut[t + 1] * f;
}

static void dt_iop_estimate_exp(const float *const x, const float *const y, const int num, float *coeff)
{
  const float x0 = x[num - 1], y0 = y[num - 1];
  float g = 0.0f;
  int cnt = 0;
  for(int k = 0; k < num - 1; k++)
  {
    const float yy = y[k] / y0, xx = x[k] / x0;
    if(yy > 0.0f && xx > 0.0f)
    {
      const float gg = logf(y[k] / y0) / logf(x[k] / x0);
      g += gg;
      cnt++;
    }
  }
  if(cnt)
    g *= 1.0f / cnt;
  else
    g = 1.0f;
  coeff[0] = 1.0f / x0;
  coeff[1] = y0;
  coeff[2] = g;
}

int main(int argc, char **argv)
{
  if(argc < 2)
  {
    fprintf(stderr, "usage: %s <lut.f32>\n", argv[0]);
    return 2;
  }
  FILE *f = fopen(argv[1], "rb");
  if(!f) { perror(argv[1]); return 1; }
  float *all = malloc(sizeof(float) * 3 * 0x10000);
  if(fread(all, sizeof(float), 3 * 0x10000, f) != 3 * 0x10000)
  {
    fprintf(stderr, "%s: short read\n", argv[1]);
    return 1;
  }
  fclose(f);
  const float x[4] = { 0.7f, 0.8f, 0.9f, 1.0f };
  for(int c = 0; c < 3; c++)
  {
    const float *lut = all + (size_t)c * 0x10000;
    if(lut[0] == -1.0f)
    {
      printf("channel %d: linear (sentinel -1), no fit\n", c);
      continue;
    }
    float y[4];
    for(int i = 0; i < 4; i++) y[i] = _lerp_u_lut(lut, x[i]);
    float coeff[3];
    dt_iop_estimate_exp(x, y, 4, coeff);
    printf("channel %d: y = %.9g %.9g %.9g %.9g\n", c, y[0], y[1], y[2], y[3]);
    printf("           coeff = %08x %08x %08x  (%.9g %.9g %.9g)\n",
           *(const unsigned *)&coeff[0], *(const unsigned *)&coeff[1], *(const unsigned *)&coeff[2],
           coeff[0], coeff[1], coeff[2]);
  }
  free(all);
  return 0;
}
