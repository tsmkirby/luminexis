// Find the exact grouping of step 4.1: every operand order *and* every association.
//
// `q41.c` proves the source's expression, built with `build.ninja`'s flags, reproduces the shipped
// `PQ_Dir` on every lane of every capture. `q41solve.c` proves it is *not* any of the six
// groupings of the operands in the source's own order. gcc chooses its own operand order for a
// reassociated sum (the shipped GIMPLE prints `Q_Stat = Q[indx4] + (Q[indx2] + Q[indx3+1])`, whose
// terms are a permutation of the source's), so the tree to transcribe is a permutation plus an
// association.
//
// This enumerates 6 permutations x 3 associations for `P_Stat`, the same for `Q_Stat`, and both
// denominator orders, with every operation forced into its own rounding at `-O2`.
//
//     build: gcc -O2 -std=c99 -o cref/probe/q41perm.exe cref/probe/q41perm.c
//     run:   q41perm.exe <dir> <filters-hex> <tileRows> <tileCols>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>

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

static const int PERM[6][3] = {{0,1,2},{0,2,1},{1,0,2},{1,2,0},{2,0,1},{2,1,0}};

// (a op b) op c, (a op c) op b, a op (b op c), each operation rounded.
static float grp(int g, float a, float b, float c)
{
  volatile float t;
  switch (g) {
    case 0: t = a + b; return t + c;
    case 1: t = a + c; return t + b;
    default: t = b + c; return a + t;
  }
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

  static int hits[6][3][6][3][2];
  memset(hits, 0, sizeof hits);
  int total = 0;
  for(int row = 4; row < tileRows - 4; row++)
  {
    for(int col = 4 + (FC(row, 0, filters) & 1), indx = row * W + col, indx2 = indx / 2,
            indx3 = (indx - W - 1) / 2, indx4 = (indx + W - 1) / 2;
        col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++)
    {
      total++;
      const float pt[3] = {P[indx3], P[indx2], P[indx4 + 1]};
      const float qt[3] = {Q[indx3 + 1], Q[indx2], Q[indx4]};
      for (int pp = 0; pp < 6; pp++)
        for (int gp = 0; gp < 3; gp++) {
          volatile float pv = fmaxf(grp(gp, pt[PERM[pp][0]], pt[PERM[pp][1]], pt[PERM[pp][2]]),
                                    epssq);
          for (int qp = 0; qp < 6; qp++)
            for (int gq = 0; gq < 3; gq++) {
              volatile float qv = fmaxf(grp(gq, qt[PERM[qp][0]], qt[PERM[qp][1]],
                                            qt[PERM[qp][2]]), epssq);
              for (int d = 0; d < 2; d++) {
                volatile float den = d ? (qv + pv) : (pv + qv);
                volatile float r = pv / den;
                if (!memcmp((const void *)&r, &shipped[indx2], 4)) hits[pp][gp][qp][gq][d]++;
              }
            }
        }
    }
  }
  printf("step 4.1, %d lanes\n", total);
  int best = 0;
  for (int pp = 0; pp < 6; pp++) for (int gp = 0; gp < 3; gp++)
    for (int qp = 0; qp < 6; qp++) for (int gq = 0; gq < 3; gq++) for (int d = 0; d < 2; d++) {
      int h = hits[pp][gp][qp][gq][d];
      if (h > best) best = h;
      if (h == total)
        printf("  FULL  P perm %d%d%d g%d   Q perm %d%d%d g%d   den %s\n",
               PERM[pp][0], PERM[pp][1], PERM[pp][2], gp,
               PERM[qp][0], PERM[qp][1], PERM[qp][2], gq, d ? "Q+P" : "P+Q");
    }
  printf("  best any combination: %d of %d (%d differ)\n", best, total, total - best);
  return 0;
}
