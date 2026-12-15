// What tree does the shipped build give each column of `rcd.c:205`?
//
// `cref/probe/tu.optimized` prints four body trees and four peeled ones for the horizontal high
// pass, but *which column* gets which is the thing the port has to know, and reading it off the
// SSA is easy to get wrong: the SLP lanes reuse loads across columns, so a lane's operands are
// not the operands of its own window written in the same order.
//
// This compiles step 1.2's horizontal loop verbatim - the same loop, the same flags as
// `build.ninja` - and writes `bufferH` for one row. `cref/probe/hpmap.py` then evaluates every
// candidate tree at every column and names the one the shipped build actually used.
//
//     hpmap.exe <plane.f32> <row> <tileCols> <out.f32>     # bufferH for that row
//
// The plane must be `112 * 112` floats, which is the tile scratch's own layout: the loop's last
// columns read into the next row exactly as it does there.

#include <stdio.h>
#include <stdlib.h>
#include <math.h>

#define W 112
static inline float sqrf(const float a) { return a * a; }

// The row is passed in as `row`, so `cfa` is the whole plane and the loop is the source's.
static void step12(const float *cfa, const int row, const int tileCols, float *bufferH)
{
  for (int col = 3, indx = row * W + col; col < tileCols - 3; col++, indx++)
  {
    bufferH[col - 3] = sqrf((cfa[indx - 3] - cfa[indx - 1] - cfa[indx + 1] + cfa[indx + 3])
                            - 3.0f * (cfa[indx - 2] + cfa[indx + 2]) + 6.0f * cfa[indx]);
  }
}

int main(int argc, char **argv)
{
  if (argc < 5) { fprintf(stderr, "usage: plane row tileCols out\n"); return 2; }
  FILE *f = fopen(argv[1], "rb");
  if (!f) { fprintf(stderr, "open %s\n", argv[1]); return 1; }
  static float cfa[W * W];
  if (fread(cfa, sizeof(float), W * W, f) != (size_t)(W * W)) { fprintf(stderr, "short\n"); return 1; }
  fclose(f);
  const int row = atoi(argv[2]);
  const int tileCols = atoi(argv[3]);
  static float bufferH[W];
  for (int i = 0; i < W; i++) bufferH[i] = 0.0f;
  step12(cfa, row, tileCols, bufferH);
  FILE *o = fopen(argv[4], "wb");
  if (!o) { fprintf(stderr, "open out\n"); return 1; }
  fwrite(bufferH, sizeof(float), W, o);
  fclose(o);
  return 0;
}
