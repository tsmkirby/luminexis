/* P4-45: the fit with `-ffast-math`'s reciprocal, transcribed.

   `p445_fit4` shows the third term's `logf(y/y0) / logf(x/x0)` is the reciprocal
   multiply `ln_y * (1/ln_x)` in the shipped build. This runs the whole
   `dt_iop_estimate_exp` that way, in f32, with the sum left to right and the
   `g *= 1.0f/cnt` the source writes (three terms, so `cnt` is 3).

   usage: p445_fit5 <lut.f32> */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CLAMPS(A, L, H) ((A) > (L) ? ((A) < (H) ? (A) : (H)) : (L))

static float _lerp_u_lut(const float *const lut, const float v)
{
  const int n = 0x10000;
  const float ft = CLAMPS(v * (n - 1), 0, n - 1);
  const int t = ft < n - 2 ? (int)ft : n - 2;
  const float f = ft - t;
  return lut[t] * (1.0f - f) + lut[t + 1] * f;
}

static unsigned bits(float f)
{
  unsigned u;
  memcpy(&u, &f, 4);
  return u;
}

int main(int argc, char **argv)
{
  FILE *f = fopen(argv[1], "rb");
  if(!f) { perror(argv[1]); return 1; }
  float *all = malloc(sizeof(float) * 3 * 0x10000);
  if(fread(all, sizeof(float), 3 * 0x10000, f) != 3 * 0x10000) return 1;
  fclose(f);
  const float x[4] = { 0.7f, 0.8f, 0.9f, 1.0f };
  for(int c = 0; c < 3; c++)
  {
    const float *lut = all + (size_t)c * 0x10000;
    if(lut[0] == -1.0f) { printf("ch %d: linear\n", c); continue; }
    const float x0 = x[3], y0 = _lerp_u_lut(lut, x[3]);
    float g = 0.0f;
    for(int k = 0; k < 3; k++)
    {
      const float y = _lerp_u_lut(lut, x[k]);
      const float ln_y = logf(y / y0);
      const float ln_x = logf(x[k] / x0);
      g += ln_y * (1.0f / ln_x);
    }
    const float gr = g * (1.0f / 3.0f);
    const float gd = g / 3.0f;
    printf("ch %d: g=%08x  g*(1/3)=%08x  g/3=%08x\n", c, bits(g), bits(gr), bits(gd));
  }
  free(all);
  return 0;
}
