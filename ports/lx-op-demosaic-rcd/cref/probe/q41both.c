// Can the right grouping *plus* the hardware reciprocal reproduce the shipped `PQ_Dir` exactly?
//
// `q41div.c` showed, on the shipped build's own bit-exact planes:
//
//     div  2232/5408 differ     rcp1  828/5408     rcp2  880/5408
//
// so the reciprocal form is a large part of the answer but not all of it. This crosses the four
// arithmetic forms against every grouping of the two three-term sums and both denominator orders,
// and reports the best combination - which says whether the statement is a tree the port can
// write, or whether something else (addressing, or a load the SLP body shares) is involved.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/q41both.exe cref/probe/q41both.c
//     run:   q41both.exe <dir> <filters-hex> <tileRows> <tileCols>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>
#include <xmmintrin.h>

#define W 112
#define epssq 1e-10f
#define NPERM 6
#define NGRP 3
#define NFORM 4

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

static const int PERM[NPERM][3] = {{0,1,2},{0,2,1},{1,0,2},{1,2,0},{2,0,1},{2,1,0}};

static float grp(int g, float a, float b, float c)
{
  volatile float t;
  switch (g) {
    case 0: t = a + b; return t + c;
    case 1: t = a + c; return t + b;
    default: t = b + c; return a + t;
  }
}

static float rcpss(float b) { return _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(b))); }

static float form(int f, float a, float b)
{
  volatile float av = a, bv = b;
  switch (f) {
    case 0: return av / bv;
    case 1: { volatile float r = rcpss(bv); volatile float t = 2.0f - bv * r; return av * (r * t); }
    case 2: { volatile float r = rcpss(bv); volatile float t = 2.0f - bv * r;
              volatile float r2 = r * t; volatile float t2 = 2.0f - bv * r2; return av * (r2 * t2); }
    default: { volatile float r = rcpss(bv); return av * r; }
  }
}

// hits[form][p_perm][p_grp][q_perm][q_grp][den]
static int hits[NFORM][NPERM][NGRP][NPERM][NGRP][2];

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

  memset(hits, 0, sizeof hits);
  int total = 0;
  for (int row = 4; row < tileRows - 4; row++)
    for (int col = 4 + (FC(row, 0, filters) & 1), indx = row * W + col, indx2 = indx / 2,
             indx3 = (indx - W - 1) / 2, indx4 = (indx + W - 1) / 2;
         col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++) {
      total++;
      const float pt[3] = {P[indx3], P[indx2], P[indx4 + 1]};
      const float qt[3] = {Q[indx3 + 1], Q[indx2], Q[indx4]};
      for (int pp = 0; pp < NPERM; pp++)
        for (int gp = 0; gp < NGRP; gp++) {
          volatile float pv = fmaxf(grp(gp, pt[PERM[pp][0]], pt[PERM[pp][1]], pt[PERM[pp][2]]),
                                    epssq);
          for (int qp = 0; qp < NPERM; qp++)
            for (int gq = 0; gq < NGRP; gq++) {
              volatile float qv = fmaxf(grp(gq, qt[PERM[qp][0]], qt[PERM[qp][1]],
                                            qt[PERM[qp][2]]), epssq);
              for (int d = 0; d < 2; d++) {
                volatile float den = d ? (qv + pv) : (pv + qv);
                for (int f = 0; f < NFORM; f++) {
                  volatile float r = form(f, pv, den);
                  if (!memcmp((const void *)&r, &ship[indx2], 4))
                    hits[f][pp][gp][qp][gq][d]++;
                }
              }
            }
        }
    }

  printf("step 4.1, %d lanes\n", total);
  static const char *fname[NFORM] = {"div", "rcp1", "rcp2", "rcp0"};
  int best = 0, bestf = -1;
  for (int f = 0; f < NFORM; f++) {
    int b = 0;
    for (int pp = 0; pp < NPERM; pp++) for (int gp = 0; gp < NGRP; gp++)
      for (int qp = 0; qp < NPERM; qp++) for (int gq = 0; gq < NGRP; gq++)
        for (int d = 0; d < 2; d++) {
          if (hits[f][pp][gp][qp][gq][d] > b) b = hits[f][pp][gp][qp][gq][d];
          if (hits[f][pp][gp][qp][gq][d] == total)
            printf("  FULL  %s  P%dg%d Q%dg%d den=%s\n", fname[f], pp, gp, qp, gq,
                   d ? "Q+P" : "P+Q");
        }
    printf("  best with %-5s %d of %d (%d differ)\n", fname[f], b, total, total - b);
    if (b > best) { best = b; bestf = f; }
  }
  printf("  overall best: %s, %d of %d (%d differ)\n", bestf >= 0 ? fname[bestf] : "?",
         best, total, total - best);
  return 0;
}
