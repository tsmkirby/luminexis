/* P4-45: which of the shipped lowering's changes are load-bearing for PQ/HLG?

Four candidate grids, each built without -ffast-math (the forms are written out):

  0  the source text, verbatim, with `i / (size - 1)`
  1  the source text's fct, with the f32 reciprocal grid `(float)i * (1.0f/(size-1))`
  2  the reciprocal grid and HLG's reassociation, no folded constant multiplies
  3  the full transcription (`p445_pq2.c`)

Each prints how many of the captured 4096 TRC rows it misses, so the report can
say which change moved which row.
*/
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <lcms2.h>

#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX(a, b) ((a) > (b) ? (a) : (b))

static double PQ_src(double x)
{
  static const double M1 = 2610.0 / 16384.0;
  static const double M2 = (2523.0 / 4096.0) * 128.0;
  static const double C1 = 3424.0 / 4096.0;
  static const double C2 = (2413.0 / 4096.0) * 32.0;
  static const double C3 = (2392.0 / 4096.0) * 32.0;
  if(x == 0.0) return 0.0;
  const double sign = x;
  x = fabs(x);
  const double xpo = pow(x, 1.0 / M2);
  const double num = MAX(xpo - C1, 0.0);
  const double den = C2 - C3 * xpo;
  const double res = pow(num / den, 1.0 / M1);
  return copysign(res, sign);
}

static double HLG_src(double x)
{
  static const double Beta = 0.04;
  static const double RA = 5.591816309728916;
  static const double B = 0.28466892;
  static const double C = 0.5599107295;
  double e = MAX(x * (1.0 - Beta) + Beta, 0.0);
  if(e == 0.0) return 0.0;
  const double sign = e;
  e = fabs(e);
  double res = 0.0;
  if(e <= 0.5)
    res = e * e / 3.0;
  else
    res = (exp((e - C) * RA) + B) / 12.0;
  return copysign(res, sign);
}

/* variant 2: the grid and the reassociation only */
static double HLG_reassoc(double x)
{
  static const double RA = 5.591816309728916;
  static const double B = 0.28466892;
  static const double C = 0.5599107295;
  const double t = x * 0.96;
  const double e = t + 0.04;
  if(e <= 0.5) return e * e / 3.0;
  return (exp((t - (C - 0.04)) * RA) + B) / 12.0;
}

static double PQ_lowered(double x, float xf)
{
  static const double M1 = 2610.0 / 16384.0;
  static const double M2 = (2523.0 / 4096.0) * 128.0;
  static const double C1 = 3424.0 / 4096.0;
  static const double C2 = (2413.0 / 4096.0) * 32.0;
  static const double C3 = (2392.0 / 4096.0) * 32.0;
  if(xf == 0.0f) return 0.0;
  const double xpo = pow(fabs(x), 1.0 / M2);
  const double num = (xpo > C1) ? (xpo - C1) : 0.0;
  const double den = C2 - (xpo * C3);
  return copysign(pow(num / den, 1.0 / M1), x);
}

static double HLG_lowered(double x)
{
  static const double RA = 5.591816309728916;
  static const double B = 0.28466892;
  static const double C = 0.5599107295;
  const double t = x * 0.96;
  if(x <= (0.5 - 0.04) / 0.96)
  {
    const double e = t + 0.04;
    return (e * e) * (1.0 / 3.0);
  }
  const double ex = exp((t - (C - 0.04)) * RA);
  if(ex < 12.0 - B) return (ex + B) * (1.0 / 12.0);
  return 1.0;
}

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

static int check(const char *label, int hlg, int variant)
{
  const char *icc = hlg ? "C:/Dev/LUMINEXIS/ports/fixtures/colorout/builtins-t23i0.profile.icc"
                        : "C:/Dev/LUMINEXIS/ports/fixtures/colorout/builtins-t22i0.profile.icc";
  static unsigned short want[4096];
  const int nw = read_trc16(icc, want, 4096);
  float values[4096];
  const float inv = 1.0f / 4095.0f;
  for(int i = 0; i < 4096; i++)
  {
    const float xf = variant == 0 ? (float)i / (4096 - 1) : (float)i * inv;
    const double x = (double)xf;
    double y;
    if(!hlg)
    {
      const double r = variant == 3 ? PQ_lowered(x, xf) : PQ_src(x);
      y = MIN(r, 1.0f);
    }
    else if(variant == 0)
      y = MIN(HLG_src(x), 1.0f);
    else if(variant == 1)
      y = MIN(HLG_src(x), 1.0f);
    else if(variant == 2)
      y = MIN(HLG_reassoc(x), 1.0f);
    else
      y = HLG_lowered(x);
    values[i] = (float)y;
  }
  cmsToneCurve *c = cmsBuildTabulatedToneCurveFloat(NULL, 4096, values);
  const unsigned short *t16 = cmsGetToneCurveEstimatedTable(c);
  int bad = 0, first = -1;
  for(int i = 0; i < nw; i++)
    if(t16[i] != want[i])
    {
      if(first < 0) first = i;
      bad++;
    }
  printf("  %-28s %s: %d of %d rows differ%s\n", label, hlg ? "HLG" : "PQ  ", bad, nw,
         first < 0 ? "" : "");
  if(first >= 0) printf("      first row %d: got %u want %u\n", first, t16[first], want[first]);
  cmsFreeToneCurve(c);
  return bad;
}

int main(void)
{
  printf("variant 0: the source text, with i/(size-1)\n");
  check("source text", 0, 0);
  check("source text", 1, 0);
  printf("variant 1: the f32 reciprocal grid, source-text fct\n");
  check("reciprocal grid", 0, 1);
  check("reciprocal grid", 1, 1);
  printf("variant 2: reciprocal grid + HLG reassociation\n");
  check("+ reassociation", 1, 2);
  printf("variant 3: the full transcription\n");
  check("transcribed", 0, 3);
  check("transcribed", 1, 3);
  return 0;
}
