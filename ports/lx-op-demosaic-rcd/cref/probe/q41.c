// Recompute step 4.1 (`rcd.c:279-287`) from the traced `P_CDiff_Hpf`/`Q_CDiff_Hpf` planes and
// compare with the traced `PQ_Dir`, both dumped by `cref/trace_ship.exe` from the shipped build.
//
// Built with the same flags as that harness, so if the source expression reproduces the shipped
// plane bit for bit, the statement is not lane-dependent and any residual is the port's; if it
// does not, the difference is gcc's lowering of this statement and nothing else.
//
//     build: gcc -O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations -std=c99 -o cref/probe/q41.exe cref/probe/q41.c
//     run:   q41.exe <dir> <filters-hex> <tileRows> <tileCols>
//
// `dir` is a directory `trace_ship.exe` wrote.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>

#define W 112
#define w1 W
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
  if (fread(p, 1, len, f) != (size_t)len) { fprintf(stderr, "read %s\n", path); exit(1); }
  fclose(f);
  *n = len / 4;
  return p;
}

int main(int argc, char **argv)
{
  if (argc < 5) { fprintf(stderr, "usage: dir filters tileRows tileCols\n"); return 2; }
  const char *dir = argv[1];
  const uint32_t filters = (uint32_t)strtoul(argv[2], NULL, 0);
  const int tileRows = atoi(argv[3]);
  const int tileCols = atoi(argv[4]);

  char path[4096];
  size_t n;
  snprintf(path, sizeof path, "%s/pcd.f32", dir);
  float *P = read_f32(path, &n);
  snprintf(path, sizeof path, "%s/qcd.f32", dir);
  float *Q = read_f32(path, &n);
  snprintf(path, sizeof path, "%s/pq.f32", dir);
  float *shipped = read_f32(path, &n);
  size_t half = (size_t)W * W / 2;

  float *got = calloc(half, sizeof(float));
  for(int row = 4; row < tileRows - 4; row++)
  {
    for(int col = 4 + (FC(row, 0, filters) & 1), indx = row * W + col, indx2 = indx / 2,
            indx3 = (indx - w1 - 1) / 2, indx4 = (indx + w1 - 1) / 2;
        col < tileCols - 4; col += 2, indx += 2, indx2++, indx3++, indx4++)
    {
      const float P_Stat = fmaxf(epssq, P[indx3] + P[indx2] + P[indx4 + 1]);
      const float Q_Stat = fmaxf(epssq, Q[indx3 + 1] + Q[indx2] + Q[indx4]);
      got[indx2] = P_Stat / (P_Stat + Q_Stat);
    }
  }

  int differ = 0, total = 0;
  unsigned long long maxulp = 0;
  for(int row = 4; row < tileRows - 4; row++)
  {
    for(int col = 4 + (FC(row, 0, filters) & 1), indx2 = (row * W + col) / 2;
        col < tileCols - 4; col += 2, indx2++)
    {
      total++;
      if(!memcmp(&got[indx2], &shipped[indx2], 4)) continue;
      differ++;
      int32_t a, b;
      memcpy(&a, &got[indx2], 4);
      memcpy(&b, &shipped[indx2], 4);
      int64_t d = (int64_t)a - (int64_t)b;
      if(d < 0) d = -d;
      if((unsigned long long)d > maxulp) maxulp = (unsigned long long)d;
    }
  }
  printf("step 4.1 from the traced planes: %d of %d differ (max %llu ulp)\n",
         differ, total, maxulp);
  return 0;
}
