// Does the shipped step 4.1 divide with `rcpps` plus Newton-Raphson, lane-keyed?
//
// `cref/q41all.py` shows no standalone build of the source's statement reproduces the shipped
// `PQ_Dir` from the shipped build's own bit-exact `P_CDiff_Hpf`/`Q_CDiff_Hpf` - not the plain
// expression, not the shipped flags, and not any of the 108 permutations x associations of its
// three-term sums. Nor does any constant offset on its six read cursors (`q41addr.py`). What is
// left is the *operation*: `objdump` on the shipped translation unit shows the vectorised bodies
// dividing with `rcpps` plus one Newton step, and the scalar tails with `divss`.
//
// This computes the ratio three ways on the real planes, using the real instruction:
//
//   div     `a / b`                              (what the source writes, and the port)
//   rcp1    `a * rcpss(b) * (2 - b*rcpss(b))`    (what the vector body executes)
//   rcp2    two Newton steps                     (what `-O3` emits for a packed divide)
//
// and reports, per lane class, how many lanes each reproduces.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/q41div.exe cref/probe/q41div.c
//     run:   q41div.exe <dir> <filters-hex> <tileRows> <tileCols>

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

// `rcpss`: the hardware's 12-bit reciprocal estimate.
static inline float rcpss(float b)
{
  __m128 v = _mm_set_ss(b);
  return _mm_cvtss_f32(_mm_rcp_ss(v));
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
    case 3: return av * rcpss(bv);
  }
  return 0.0f;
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
  float *shipped = read_f32(path, &n);

  static const char *names[4] = {"div", "rcp1", "rcp2", "rcp0"};
  int hit[4] = {0, 0, 0, 0};
  int cls[4][4];
  int cls_n[4];
  memset(cls, 0, sizeof cls);
  memset(cls_n, 0, sizeof cls_n);
  int total = 0;
  // Per column, which form reproduces every row of that column.
  static int col_hit[W][4];
  static int col_n[W];
  memset(col_hit, 0, sizeof col_hit);
  memset(col_n, 0, sizeof col_n);
  for(int row = 4; row < tileRows - 4; row++)
  {
    for(int col = 4 + (FC(row, 0, filters) & 1), indx = row * W + col, indx2 = indx / 2,
            indx3 = (indx - W - 1) / 2, indx4 = (indx + W - 1) / 2;
        col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++)
    {
      total++;
      const int off = ((col - (4 + (FC(row, 0, filters) & 1))) / 2) & 3;
      cls_n[off]++;
      col_n[col]++;
      volatile float ps = fmaxf(P[indx3] + P[indx2] + P[indx4 + 1], epssq);
      volatile float qs = fmaxf(Q[indx3 + 1] + Q[indx2] + Q[indx4], epssq);
      volatile float den = ps + qs;
      for (int h = 0; h < 4; h++) {
        volatile float r = ratio(ps, den, h);
        if (!memcmp((const void *)&r, &shipped[indx2], 4)) { hit[h]++; cls[h][off]++; col_hit[col][h]++; }
      }
    }
  }
  printf("step 4.1, %d lanes: ", total);
  for (int h = 0; h < 4; h++) printf("%s %d/%d  ", names[h], total - hit[h], total);
  printf("\n");
  for (int h = 0; h < 4; h++)
    printf("  %-5s by lane class: %d/%d %d/%d %d/%d %d/%d\n", names[h],
           cls_n[0] - cls[h][0], cls_n[0], cls_n[1] - cls[h][1], cls_n[1],
           cls_n[2] - cls[h][2], cls_n[2], cls_n[3] - cls[h][3], cls_n[3]);
  // Which single form explains every row of each column, printed as runs.
  printf("  per column, forms that explain every row: ");
  int last = -1;
  for (int col = 4; col < tileCols - 4; col++) {
    if (!col_n[col]) continue;
    int mask = 0;
    for (int h = 0; h < 4; h++) if (col_hit[col][h] == col_n[col]) mask |= 1 << h;
    if (mask != last) { printf(" %d:%c%c%c%c", col,
        (mask&1)?'d':'.', (mask&2)?'1':'.', (mask&4)?'2':'.', (mask&8)?'0':'.'); last = mask; }
  }
  printf("\n");
  return 0;
}
