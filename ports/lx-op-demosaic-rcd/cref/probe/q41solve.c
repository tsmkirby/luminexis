// Which grouping of step 4.1 reproduces the shipped `PQ_Dir`, lane for lane?
//
// `q41.c` shows the source's own expression, compiled with the shipped flags, reproduces the
// shipped plane exactly (0 of 5408 on every fixture tried). So the tree gcc emits for this
// statement is recoverable - but a naive Python model of it is not, because the reassociation
// gcc applies (`-fno-associative-math` off) is not one of the 6 groupings of three terms written
// left to right: the dump shows `Q_Stat = Q[c] + (Q[a] + Q[b])` with the operands in its own order.
//
// This enumerates every grouping in C, forcing each operation into its own rounding with
// `volatile`, so the enumeration is not itself reassociated.
//
//     build: gcc -O2 -std=c99 -o cref/probe/q41solve.exe cref/probe/q41solve.c
//     run:   q41solve.exe <dir> <filters-hex> <tileRows> <tileCols>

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

// A sum of three terms, grouped one of 3 ways, each operation rounded separately.
static float grp(int g, float a, float b, float c)
{
  volatile float ab, ac, bc;
  switch (g) {
    case 0: ab = a + b; return ab + c;
    case 1: ac = a + c; return ac + b;
    case 2: bc = b + c; return a + bc;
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

  // For every (P grouping, Q grouping, denominator order) count the lanes it reproduces.
  int hits[3][3][2];
  memset(hits, 0, sizeof hits);
  int total = 0;
  for(int row = 4; row < tileRows - 4; row++)
  {
    for(int col = 4 + (FC(row, 0, filters) & 1), indx = row * W + col, indx2 = indx / 2,
            indx3 = (indx - W - 1) / 2, indx4 = (indx + W - 1) / 2;
        col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++)
    {
      total++;
      const float p1 = P[indx3], p2 = P[indx2], p3 = P[indx4 + 1];
      const float q1 = Q[indx3 + 1], q2 = Q[indx2], q3 = Q[indx4];
      for (int gp = 0; gp < 3; gp++) {
        volatile float pv = fmaxf(grp(gp, p1, p2, p3), epssq);
        for (int gq = 0; gq < 3; gq++) {
          volatile float qv = fmaxf(grp(gq, q1, q2, q3), epssq);
          for (int d = 0; d < 2; d++) {
            volatile float den = d ? (qv + pv) : (pv + qv);
            volatile float r = pv / den;
            if (!memcmp((const void *)&r, &shipped[indx2], 4)) hits[gp][gq][d]++;
          }
        }
      }
    }
  }
  printf("step 4.1 over the traced planes: %d lanes\n", total);
  for (int gp = 0; gp < 3; gp++)
    for (int gq = 0; gq < 3; gq++)
      for (int d = 0; d < 2; d++)
        if (hits[gp][gq][d] == total)
          printf("  FULL MATCH  P=%d Q=%d den=%s\n", gp, gq, d ? "Q+P" : "P+Q");
  for (int gp = 0; gp < 3; gp++)
    for (int gq = 0; gq < 3; gq++)
      printf("  P=%d Q=%d  P+Q:%d  Q+P:%d  of %d\n", gp, gq, hits[gp][gq][0], hits[gp][gq][1], total);
  return 0;
}
