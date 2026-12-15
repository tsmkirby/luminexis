// Which arrangement of the Newton step does the object actually execute?
//
// The disassembly at `181a4` is
//
//     rcpps xmm2,xmm0      r  = rcpss(d)
//     mulps xmm0,xmm2      s  = d*r
//     movaps xmm3,xmm2
//     addps xmm3,xmm2      t  = r + r          (= 2r, rounded)
//     mulps xmm0,xmm2      u  = s*r
//     subps xmm2,xmm3      v  = t - u          (= 2r - (d*r)*r)
//     mulps xmm1,xmm2      a * v
//
// which is `2r - (d*r)*r`, *not* the algebraically equal `r*(2 - d*r)`: the two round differently.
// `q41div.c` measured the second, so its 828-of-5408 was a floor for the wrong expression.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/q41nr.exe cref/probe/q41nr.c
//     run:   q41nr.exe <dir> <filters-hex> <tileRows> <tileCols>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>
#include <xmmintrin.h>

#define W 112
#define epssq 1e-10f

static inline int FC(int row, int col, const uint32_t filters)
{
  return (filters >> ((((row) << 1 & 14) + ((col) & 1)) << 1) & 3);
}

static float *read_f32(const char *path, size_t *n)
{
  FILE *f = fopen(path, "rb");
  if (!f) { fprintf(stderr, "open %s\n", path); exit(1); }
  fseek(f, 0, SEEK_END);
  long len = ftell(f);
  fseek(f, 0, SEEK_SET);
  float *p = malloc(len);
  if (fread(p, 1, len, f) != (size_t)len) { exit(1); }
  fclose(f);
  *n = len / 4;
  return p;
}

static float rcpss(float b) { return _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(b))); }

// `r*(2 - d*r)`: what q41div.c measured.
static float form_nr(float a, float d)
{
  volatile float r = rcpss(d);
  volatile float t = 2.0f - d * r;
  return a * (r * t);
}

// `2r - (d*r)*r`: what the object's instruction sequence computes.
static float form_asm(float a, float d)
{
  volatile float r = rcpss(d);
  volatile float s = d * r;
  volatile float t = r + r;
  volatile float u = s * r;
  volatile float v = t - u;
  return a * v;
}

// The same, without the `rcpps` (a true reciprocal), to separate the estimate from the arrangement.
static float form_asm_div(float a, float d)
{
  volatile float r = 1.0f / d;
  volatile float s = d * r;
  volatile float t = r + r;
  volatile float u = s * r;
  volatile float v = t - u;
  return a * v;
}

int main(int argc, char **argv)
{
  if (argc < 5) { fprintf(stderr, "usage: dir filters tileRows tileCols\n"); return 2; }
  const uint32_t filters = (uint32_t)strtoul(argv[2], NULL, 0);
  const int tileRows = atoi(argv[3]);
  const int tileCols = atoi(argv[4]);
  char path[4096];
  size_t n;
  snprintf(path, sizeof path, "%s/pcd.f32", argv[1]);
  float *P = read_f32(path, &n);
  snprintf(path, sizeof path, "%s/qcd.f32", argv[1]);
  float *Q = read_f32(path, &n);
  snprintf(path, sizeof path, "%s/pq.f32", argv[1]);
  float *ship = read_f32(path, &n);

  int d_div = 0, d_nr = 0, d_asm = 0, d_asmd = 0, total = 0;
  for (int row = 4; row < tileRows - 4; row++)
    for (int col = 4 + (FC(row, 0, filters) & 1), indx = row * W + col, indx2 = indx / 2,
             indx3 = (indx - W - 1) / 2, indx4 = (indx + W - 1) / 2;
         col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++) {
      total++;
      volatile float ps = fmaxf(P[indx3] + P[indx2] + P[indx4 + 1], epssq);
      volatile float qs = fmaxf(Q[indx3 + 1] + Q[indx2] + Q[indx4], epssq);
      volatile float den = ps + qs;
      const float want = ship[indx2];
      volatile float r;
      r = ps / den;                       if (memcmp((const void *)&r, &want, 4)) d_div++;
      r = form_nr(ps, den);               if (memcmp((const void *)&r, &want, 4)) d_nr++;
      r = form_asm(ps, den);              if (memcmp((const void *)&r, &want, 4)) d_asm++;
      r = form_asm_div(ps, den);          if (memcmp((const void *)&r, &want, 4)) d_asmd++;
    }
  printf("step 4.1, %d lanes: div %d   nr r*(2-dr) %d   asm 2r-(dr)r %d   asm+exact-rcp %d\n",
         total, d_div, d_nr, d_asm, d_asmd);
  return 0;
}
