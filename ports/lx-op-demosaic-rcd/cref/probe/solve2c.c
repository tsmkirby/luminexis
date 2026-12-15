// Which exact expression does the shipped build use for step 2 (`rcd.c:221-231`)?
//
// Step 2 reads only `cfa` and writes only `lpf`; `cref/stagetable.py` reports `cfa` bit-exact and
// `lpf` differing on 18,898 of 1,837,080 lanes now that the two ratio statements are exact. So the
// statement can be solved in isolation, the same way `q41nr.c` solved step 4.1.
//
// This enumerates every pairing of each four-tap ring, every grouping of the three-term outer sum,
// and both scale orders, with every operation rounded separately, and reports the combinations that
// reproduce the shipped `lpf` on every lane.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/solve2c.exe cref/probe/solve2c.c
//     run:   solve2c.exe <dir> <filters-hex> <tileRows> <tileCols>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>

#define W 112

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

// The three pairings of four taps (indices into the ring's own order).
static const int PAIR[3][2][2] = {
  {{0, 1}, {2, 3}},
  {{0, 2}, {1, 3}},
  {{0, 3}, {1, 2}},
};

static float ring(int p, const float *t)
{
  volatile float a = t[PAIR[p][0][0]] + t[PAIR[p][0][1]];
  volatile float b = t[PAIR[p][1][0]] + t[PAIR[p][1][1]];
  return a + b;
}

// Three-term groupings of (far, near, c0).
static float outer(int g, float f, float n, float c)
{
  volatile float t;
  switch (g) {
    case 0: t = f + n; return t + c;
    case 1: t = n + c; return f + t;
    default: t = f + c; return n + t;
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
  snprintf(path, sizeof path, "%s/cfa.f32", argv[1]);
  float *cfa = read_f32(path, &n);
  snprintf(path, sizeof path, "%s/lpf.f32", argv[1]);
  float *ship = read_f32(path, &n);

  // [far pairing][near pairing][outer][scale order]
  static int hit[3][3][3][2];
  memset(hit, 0, sizeof hit);
  int total = 0;
  for (int row = 2; row < tileRows - 2; row++)
    for (int col = 2 + (FC(row, 0, filters) & 1), indx = row * W + col, lp = indx / 2;
         col < tileCols - 2; col += 2, indx += 2, lp++) {
      total++;
      // Source order: far = (-w1-1, -w1+1, +w1-1, +w1+1), near = (-w1, +w1, -1, +1).
      const float far[4] = {cfa[indx - W - 1], cfa[indx - W + 1], cfa[indx + W - 1],
                            cfa[indx + W + 1]};
      const float near[4] = {cfa[indx - W], cfa[indx + W], cfa[indx - 1], cfa[indx + 1]};
      const float c0 = cfa[indx];
      for (int pf = 0; pf < 3; pf++)
        for (int pn = 0; pn < 3; pn++) {
          volatile float fsum = ring(pf, far), nsum = ring(pn, near);
          for (int g = 0; g < 3; g++)
            for (int s = 0; s < 2; s++) {
              volatile float fv = s ? (fsum * 0.25f) : (0.25f * fsum);
              volatile float nv = s ? (nsum * 0.5f) : (0.5f * nsum);
              volatile float r = outer(g, fv, nv, c0);
              if (!memcmp((const void *)&r, &ship[lp], 4)) hit[pf][pn][g][s]++;
            }
        }
    }

  printf("step 2, %d lanes\n", total);
  int best = 0;
  for (int pf = 0; pf < 3; pf++)
    for (int pn = 0; pn < 3; pn++)
      for (int g = 0; g < 3; g++)
        for (int s = 0; s < 2; s++) {
          if (hit[pf][pn][g][s] > best) best = hit[pf][pn][g][s];
          if (hit[pf][pn][g][s] == total)
            printf("  FULL  far pair %d  near pair %d  outer %d  scale %d\n", pf, pn, g, s);
        }
  printf("  best: %d of %d (%d differ)\n", best, total, total - best);
  // The port's own combination, for reference: far pair 0, near pair 0, outer 0, scale 1.
  printf("  port (0,0,0,1): %d of %d\n", hit[0][0][0][1], total);
  return 0;
}
