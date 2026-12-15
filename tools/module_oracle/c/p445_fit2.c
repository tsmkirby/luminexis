/* P4-45: which exact reading of `dt_iop_estimate_exp` gives the captured `0x3ee1ae78`?

   The re-captured fixtures record the real fit, so the coefficient bits are an oracle.
   This walks the plausible lowerings of `imageop_math.h:98-128` in f32 and prints each
   one's `coeff[2]` for a shaper LUT, so the port's single reading can be the one the
   capture needs rather than a guess.

   usage: p445_fit2 <lut.f32> <captured coeff[2] hex>
*/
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
  const float l1 = lut[t];
  const float l2 = lut[t + 1];
  return l1 * (1.0f - f) + l2 * f;
}

static unsigned bits(float f)
{
  unsigned u;
  memcpy(&u, &f, 4);
  return u;
}

int main(int argc, char **argv)
{
  if(argc < 3)
  {
    fprintf(stderr, "usage: %s <lut.f32> <want-hex>\n", argv[0]);
    return 2;
  }
  const unsigned want = (unsigned)strtoul(argv[2], NULL, 16);
  FILE *f = fopen(argv[1], "rb");
  if(!f) { perror(argv[1]); return 1; }
  float *all = malloc(sizeof(float) * 3 * 0x10000);
  if(fread(all, sizeof(float), 3 * 0x10000, f) != 3 * 0x10000) return 1;
  fclose(f);
  const float x[4] = { 0.7f, 0.8f, 0.9f, 1.0f };

  for(int c = 0; c < 3; c++)
  {
    const float *lut = all + (size_t)c * 0x10000;
    if(lut[0] == -1.0f) continue;
    const float y0 = _lerp_u_lut(lut, x[3]);
    float gg[3];
    for(int k = 0; k < 3; k++)
    {
      const float y = _lerp_u_lut(lut, x[k]);
      gg[k] = logf(y / y0) / logf(x[k] / x[3]);
    }
    printf("channel %d: y0 = %08x, gg = %08x %08x %08x\n", c, bits(y0), bits(gg[0]), bits(gg[1]), bits(gg[2]));

    const float s01 = (gg[0] + gg[1]) + gg[2];
    const float s02 = gg[0] + (gg[1] + gg[2]);
    const float s03 = (gg[0] + gg[2]) + gg[1];
    struct { const char *name; float v; } cands[] = {
      { "((g0+g1)+g2) * (1/3)", s01 * (1.0f / 3.0f) },
      { "((g0+g1)+g2) / 3", s01 / 3.0f },
      { "(g0+(g1+g2)) * (1/3)", s02 * (1.0f / 3.0f) },
      { "(g0+(g1+g2)) / 3", s02 / 3.0f },
      { "((g0+g2)+g1) * (1/3)", s03 * (1.0f / 3.0f) },
      { "((g0+g2)+g1) / 3", s03 / 3.0f },
      { "double sum, *(1/3)", (float)(((double)gg[0] + gg[1] + gg[2]) * (1.0 / 3.0)) },
      { "double sum, /3", (float)(((double)gg[0] + gg[1] + gg[2]) / 3.0) },
    };
    for(size_t i = 0; i < sizeof cands / sizeof cands[0]; i++)
      printf("    %-24s %08x%s\n", cands[i].name, bits(cands[i].v), bits(cands[i].v) == want ? "   <== capture" : "");
  }
  free(all);
  return 0;
}
