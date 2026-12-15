/* P4-45: the shipped lowering of darktable's PQ/HLG grid, transcribed.

   `p445_pq.c` showed the residual is not lcms: the port's model of
   `cmsBuildTabulatedToneCurveFloat` + `cmsBuildSegmentedToneCurve` reproduces the
   shipped build's own 16-bit table exactly for both grids, and the captured
   `profile.icc` TRC agrees with the shipped grid on all 4096 rows but with a
   faithful source-text build on 12 (PQ) and 11 (HLG).

   So the two grids differ, and `-fdump-tree-optimized` of the shipped
   `common/colorspaces.c` says how (functions
   `_colorspaces_create_transfer.constprop.0` for PQ and `.1` for HLG):

     * the sampling input is `(float)i * (1.0f/4095.0f)` in **f32**, not
       `i / (size - 1)`;
     * HLG's `(e - C)` with `e = x*0.96 + 0.04` is reassociated to
       `x*0.96 - (C - 0.04)`, dropping the intermediate add;
     * HLG's `/ 3.0` and `/ 12.0` are folded to `* (1.0/3.0)` and `* (1.0/12.0)`;
     * both `MIN(fct(x), 1.0f)` tests are folded into a comparison against the
       pre-image of 1.0 (PQ `res < 1.0`, HLG `exp(...) < 12 - B`).

   This file writes those forms directly, so it must be built *without*
   `-ffast-math` (the forms are already final) and is then compared against the
   fixtures by the Python driver.

   usage: p445_pq2 [--dump out.bin] */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <lcms2.h>

#define MIN(a, b) ((a) < (b) ? (a) : (b))

static double _PQ_fct_lowered(double xd, float xf)
{
  static const double M1 = 2610.0 / 16384.0;
  static const double M2 = (2523.0 / 4096.0) * 128.0;
  static const double C1 = 3424.0 / 4096.0;
  static const double C2 = (2413.0 / 4096.0) * 32.0;
  static const double C3 = (2392.0 / 4096.0) * 32.0;

  /* `if (x == 0.0) return 0.0;` — the compare is on the f32 grid value */
  if(xf == 0.0f) return 0.0;

  const double sign = xd;
  const double x = fabs(xd);

  const double xpo = pow(x, 1.0 / M2);
  /* `MAX(xpo - C1, 0.0)` becomes a forward branch on the comparison itself */
  const double num = (xpo > C1) ? (xpo - C1) : 0.0;
  const double den = C2 - (xpo * C3);
  const double res = pow(num / den, 1.0 / M1);

  return copysign(res, sign);
}

static double _HLG_fct_lowered(double x)
{
  static const double RA = 5.591816309728916;
  static const double B = 0.28466892;
  static const double C = 0.5599107295;
  /* the reassociated constants, as the dump prints them */
  static const double K1 = 0.96;              /* 1.0 - Beta */
  static const double K2 = C - 0.04;          /* (e - C) with e = x*K1 + 0.04 */
  static const double THIRD = 1.0 / 3.0;
  static const double TWELFTH = 1.0 / 12.0;
  /* the pre-image of 1.0 in the folded MIN: 12.0 - B */
  static const double ONE_EXP = 12.0 - B;
  /* (0.5 - 0.04) / 0.96, the branch on e <= 0.5 expressed in x */
  static const double HALF_X = (0.5 - 0.04) / 0.96;

  const double t = x * K1;
  if(x <= HALF_X)
  {
    /* e = t + 0.04, so e*e is (t + 0.04)^2 — GCC keeps that add here because the
       square needs it; only the `(e - C)` path above drops it */
    const double e = t + 0.04;
    const double sq = e * e;
    return sq * THIRD;
  }
  const double arg = (t - K2) * RA;
  const double ex = exp(arg);
  if(ex < ONE_EXP) return (ex + B) * TWELFTH;
  return 1.0;
}

static cmsToneCurve *create_transfer_lowered(int32_t size, double (*fct)(double, float),
                                             int hlg, float **out_values)
{
  float *values = malloc(sizeof(float) * size);
  const float inv = 1.0f / (float)(size - 1);

  for(int32_t i = 0; i < size; ++i)
  {
    const float xf = (float)i * inv;
    const double x = (double)xf;
    const double y = hlg ? _HLG_fct_lowered(x) : MIN(fct(x, xf), 1.0f);
    values[i] = (float)y;
  }

  cmsToneCurve *result = cmsBuildTabulatedToneCurveFloat(NULL, size, values);
  if(out_values)
    *out_values = values;
  else
    free(values);
  return result;
}

static double pq_shim(double x, float xf) { return _PQ_fct_lowered(x, xf); }

static int read_trc16(const char *path, unsigned short *out, int cap)
{
  FILE *f = fopen(path, "rb");
  if(!f) return -1;
  fseek(f, 0, SEEK_END);
  long n = ftell(f);
  fseek(f, 0, SEEK_SET);
  unsigned char *b = malloc(n);
  if(fread(b, 1, n, f) != (size_t)n) { fclose(f); free(b); return -1; }
  fclose(f);
  unsigned count = (unsigned)b[128] << 24 | (unsigned)b[129] << 16 | (unsigned)b[130] << 8 | b[131];
  int got = -1;
  for(unsigned k = 0; k < count; k++)
  {
    const unsigned char *e = b + 132 + 12 * k;
    if(!memcmp(e, "rTRC", 4))
    {
      unsigned off = (unsigned)e[4] << 24 | (unsigned)e[5] << 16 | (unsigned)e[6] << 8 | e[7];
      unsigned cnt = (unsigned)b[off + 8] << 24 | (unsigned)b[off + 9] << 16 | (unsigned)b[off + 10] << 8 |
                     b[off + 11];
      got = (int)cnt;
      if(got > cap) got = cap;
      for(int j = 0; j < got; j++)
      {
        const unsigned char *p = b + off + 12 + 2 * j;
        out[j] = (unsigned short)(p[0] << 8 | p[1]);
      }
      break;
    }
  }
  free(b);
  return got;
}

int main(int argc, char **argv)
{
  const char *dump = NULL;
  for(int i = 1; i < argc; i++)
    if(!strcmp(argv[i], "--dump") && i + 1 < argc) dump = argv[++i];

  static unsigned short want[4096];
  const char *icc[2] = {
    "C:/Dev/LUMINEXIS/ports/fixtures/colorout/builtins-t22i0.profile.icc",
    "C:/Dev/LUMINEXIS/ports/fixtures/colorout/builtins-t23i0.profile.icc",
  };
  const char *name[2] = { "PQ", "HLG" };

  FILE *d = dump ? fopen(dump, "wb") : NULL;
  const float inv = 1.0f / 4095.0f;
  printf("inv = %.9g (%08x)\n", (double)inv, *(const unsigned *)&inv);

  for(int k = 0; k < 2; k++)
  {
    float *values = NULL;
    cmsToneCurve *c = create_transfer_lowered(4096, pq_shim, k == 1, &values);
    if(!c) { printf("%s: lcms build failed\n", name[k]); continue; }
    const unsigned short *t16 = cmsGetToneCurveEstimatedTable(c);
    const unsigned n = cmsGetToneCurveEstimatedTableEntries(c);
    const int nw = read_trc16(icc[k], want, 4096);
    int bad = 0, first = -1;
    for(unsigned i = 0; i < n && (int)i < nw; i++)
      if(t16[i] != want[i])
      {
        if(first < 0) first = (int)i;
        bad++;
      }
    printf("%s: transcribed grid vs captured TRC: %d of %u rows differ", name[k], bad, n);
    if(first >= 0) printf(" (first %d: got %u want %u)", first, t16[first], want[first]);
    printf("\n");
    if(d)
    {
      fwrite(values, sizeof(float), 4096, d);
      fwrite(t16, sizeof(unsigned short), n, d);
    }
    cmsFreeToneCurve(c);
    free(values);
  }
  if(d) fclose(d);
  return 0;
}
