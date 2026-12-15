/* P4-45: the shipped lcms2 `cmsBuildSegmentedToneCurve` path for darktable's PQ/HLG
   curves, built with the s4 flags, next to a faithful f64 transcription.

   The darktable side is `_colorspaces_create_transfer` (colorspaces.c:387-401) with
   `_PQ_fct` (337-354) and `_HLG_fct` (357-384), verbatim. Two builds of the same
   source are compared:

     * `-O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations`, the s4
       command line, which is what the captured profile.icc TRC came out of;
     * `-O0 -fno-fast-math`, which is what a hand transcription of the source text
       amounts to.

   If the two only differ in the 4096-sample *f32* table, the residual is
   darktable's own `pow` lowering and can be transcribed. If they agree on the f32
   table and still differ on the 4096-entry 16-bit one, it is lcms' segmented
   evaluation, and the tables to compare are the ones printed below.

   usage: p445_pq [--dump out.bin] */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <lcms2.h>

#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX(a, b) ((a) > (b) ? (a) : (b))

static double _PQ_fct(double x)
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

static double _HLG_fct(double x)
{
  static const double Beta  = 0.04;
  static const double RA    = 5.591816309728916;
  static const double B     = 0.28466892;
  static const double C     = 0.5599107295;

  double e = MAX(x * (1.0 - Beta) + Beta, 0.0);

  if(e == 0.0) return 0.0;

  const double sign = e;
  e = fabs(e);

  double res = 0.0;

  if(e <= 0.5)
  {
    res = e * e / 3.0;
  }
  else
  {
    res = (exp((e - C) * RA) + B) / 12.0;
  }

  return copysign(res, sign);
}

static cmsToneCurve *create_transfer(int32_t size, double (*fct)(double), float **out_values)
{
  float *values = malloc(sizeof(float) * size);

  for(int32_t i = 0; i < size; ++i)
  {
    const double x = (float)i / (size - 1);
    const double y = MIN(fct(x), 1.0f);
    values[i] = (float)y;
  }

  cmsToneCurve *result = cmsBuildTabulatedToneCurveFloat(NULL, size, values);
  if(out_values)
    *out_values = values;
  else
    free(values);
  return result;
}

/* The 16-bit `curv` table of an ICC file, which is what the fixtures capture. */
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
  double (*fct[2])(double) = { _PQ_fct, _HLG_fct };

  FILE *d = dump ? fopen(dump, "wb") : NULL;

  for(int k = 0; k < 2; k++)
  {
    float *values = NULL;
    cmsToneCurve *c = create_transfer(4096, fct[k], &values);
    if(!c) { printf("%s: lcms build failed\n", name[k]); continue; }
    const unsigned short *t16 = cmsGetToneCurveEstimatedTable(c);
    const unsigned n = cmsGetToneCurveEstimatedTableEntries(c);
    const int nw = read_trc16(icc[k], want, 4096);
    int bad = 0, first = -1;
    for(unsigned i = 0; i < n && (int)i < nw; i++)
    {
      if(t16[i] != want[i])
      {
        if(first < 0) first = (int)i;
        bad++;
      }
    }
    printf("%s: table16 entries %u, captured %d, differing %d", name[k], n, nw, bad);
    if(first >= 0) printf(" (first row %d: got %u want %u)", first, t16[first], want[first]);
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
