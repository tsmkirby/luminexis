/* P4-45: the third fit term's last bit.

   `p445_fit.exe` (the source's own `dt_iop_estimate_exp` built with the s4 flags)
   reproduces the captured coefficient exactly, but a transcription of the source
   text in Rust comes out one ulp high on the sRGB shaper: its third `gg` is
   `3ee157bf` where the shipped build has `3ee157be`. `gg = logf(y/y0) /
   logf(x/x0)`, and `-ffast-math` licenses GCC to turn that divide into a
   reciprocal multiply. This prints both readings for the three terms.

   usage: p445_fit4 <lut.f32> */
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
  const float *lut = all;
  const float x[4] = { 0.7f, 0.8f, 0.9f, 1.0f };
  float y[4];
  for(int i = 0; i < 4; i++) y[i] = _lerp_u_lut(lut, x[i]);
  const float x0 = x[3], y0 = y[3];
  for(int k = 0; k < 3; k++)
  {
    const float ln_y = logf(y[k] / y0);
    const float ln_x = logf(x[k] / x0);
    printf("k=%d ln_y=%08x ln_x=%08x  div=%08x  recip=%08x\n", k, bits(ln_y), bits(ln_x),
           bits(ln_y / ln_x), bits(ln_y * (1.0f / ln_x)));
  }
  free(all);
  return 0;
}
