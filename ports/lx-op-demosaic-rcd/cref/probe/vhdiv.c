// Is `VH_Dir`'s division the hardware reciprocal too?
//
// `objdump --dwarf=decodedline` maps the shipped object's first `rcpps` (`0x181a4`) to **rcd.c:215**
// - `VH_Dir[indx] = V_Stat / (V_Stat + H_Stat)` - not to step 4.1. So `cref/probe/q41div.c`'s
// finding for step 4.1 has a sibling here, and this measures it the same way: the source's ratio,
// the hardware's `rcpss` with 1 and 2 Newton steps, and a true division, on the shipped build's own
// bit-exact `cfa`.
//
// The horizontal pass's lane map is the port's (`_949 _2411 _2359 _1933` over the SLP body, then
// `_2359 _769 _1933` for the peeled tail), which `cref/probe/hsweep.py` proved optimal.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/vhdiv.exe cref/probe/vhdiv.c
//     run:   vhdiv.exe <dir> <tileRows> <tileCols>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>
#include <xmmintrin.h>

#define W 112
#define W1 W
#define W2 (2 * W)
#define W3 (3 * W)
#define epssq 1e-10f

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

static inline float rcpss(float b)
{
  return _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(b)));
}

static inline float newton(float d, float r, int steps)
{
  volatile float rr = r, dd = d;
  for (int i = 0; i < steps; i++) {
    volatile float t = 2.0f - dd * rr;
    rr = rr * t;
  }
  return rr;
}

static inline float ratio(float a, float b, int how)
{
  volatile float av = a, bv = b;
  switch (how) {
    case 0: return av / bv;
    case 1: return av * newton(bv, rcpss(bv), 1);
    case 2: return av * newton(bv, rcpss(bv), 2);
    default: return av * rcpss(bv);
  }
}

// The seven-tap trees, each operation rounded.
static float hp7t(int which, float m3, float m2, float m1, float c0, float p1, float p2, float p3)
{
  volatile float a, b, c;
  switch (which) {
    case 0:  // _949
      a = p3 - p1; b = m1 + 3.0f * (p2 + m2); c = m3 + 6.0f * c0; return (a - b) + c;
    case 1:  // _2411
      a = (6.0f * c0 - p1) - m1; b = (m3 + p3) - 3.0f * (m2 + p2); return a + b;
    case 2:  // _2359
      return (6.0f * c0 + (m3 + p3)) - (3.0f * (m2 + p2) + (p1 + m1));
    case 4:  // _769
      return ((m3 + p3) - m1) + ((6.0f * c0 - p1) - 3.0f * (m2 + p2));
    default: // _1933 / hp7
      return ((m3 + p3) - p1) + ((6.0f * c0 - m1) - 3.0f * (p2 + m2));
  }
}

static float sq(float v) { return v * v; }

int main(int argc, char **argv)
{
  if (argc < 4) { fprintf(stderr, "usage: dir tileRows tileCols\n"); return 2; }
  const int tileRows = atoi(argv[2]);
  const int tileCols = atoi(argv[3]);
  char path[4096];
  size_t n;
  snprintf(path, sizeof path, "%s/cfa.f32", argv[1]);
  float *cfa = read_f32(path, &n);
  snprintf(path, sizeof path, "%s/vh.f32", argv[1]);
  float *ship = read_f32(path, &n);

  const int body = (tileCols > 10) ? 4 * ((tileCols - 11) / 4 + 1) : 0;
  static float bv[3][W - 8];
  memset(bv, 0, sizeof bv);

  static const char *names[4] = {"div", "rcp1", "rcp2", "rcp0"};
  int differ[4] = {0, 0, 0, 0};
  int total = 0;

  for (int row = 3; row < ((tileRows - 3 < 5) ? tileRows - 3 : 5); row++)
    for (int col = 4; col < tileCols - 4; col++) {
      int i = row * W + col;
      bv[row - 3][col - 4] = sq(hp7t(-1, cfa[i - W3], cfa[i - W2], cfa[i - W1], cfa[i],
                                    cfa[i + W1], cfa[i + W2], cfa[i + W3]));
    }

  int v0 = 0, v1 = 1, v2 = 2;
  for (int row = 4; row < tileRows - 4; row++) {
    static float bh[W];
    for (int col = 3; col < tileCols - 3; col++) {
      int off = col - 3, i = row * W + col;
      int which = off < body ? (off & 3) : (off - body == 0 ? 2 : (off - body == 1 ? 4 : -1));
      bh[col - 3] = sq(hp7t(which, cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i],
                            cfa[i + 1], cfa[i + 2], cfa[i + 3]));
    }
    for (int col = 4; col < tileCols - 4; col++) {
      int i = (row + 1) * W + col;
      bv[v2][col - 4] = sq(hp7t(-1, cfa[i - W3], cfa[i - W2], cfa[i - W1], cfa[i],
                                cfa[i + W1], cfa[i + W2], cfa[i + W3]));
    }
    for (int col = 4; col < tileCols - 4; col++) {
      int i = row * W + col;
      volatile float vs = fmaxf(bv[v2][col - 4] + (bv[v1][col - 4] + bv[v0][col - 4]), epssq);
      volatile float hs = fmaxf(bh[col - 2] + (bh[col - 3] + bh[col - 4]), epssq);
      volatile float den = vs + hs;
      total++;
      for (int h = 0; h < 4; h++) {
        volatile float r = ratio(vs, den, h);
        if (memcmp((const void *)&r, &ship[i], 4)) differ[h]++;
      }
    }
    int t = v0; v0 = v1; v1 = v2; v2 = t;
  }
  printf("step 1.2, %d lanes: ", total);
  for (int h = 0; h < 4; h++) printf("%s %d/%d  ", names[h], differ[h], total);
  printf("\n");
  return 0;
}
