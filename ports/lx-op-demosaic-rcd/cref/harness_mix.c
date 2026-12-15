// Harness variant that compiles one algorithm file at a different fast-math setting, so the
// capture residual can be allocated between RCD's arithmetic and PPG's.
//
// The shipped translation unit compiles `introspection_demosaic.c` - `iop/demosaic.c` plus every
// `iop/demosaicing/*.c` - with one flag set, so `-ffast-math` applies to both RCD and PPG at
// once. `RCD_MODE`/`PPG_MODE` = `ship` or `ieee` select, per file, which lowering that file gets;
// `rcd.c` additionally carries its own `#pragma GCC optimize` (rcd.c:63-66) which fixes
// `fp-contract`, `finite-math-only` and `no-math-errno` but not association or reciprocals, so
// `no-fast-math` still reaches it from outside.
//
//     gcc -O3 -ffast-math ... -DRCD_MODE=ship -DPPG_MODE=ieee harness_mix.c -o mix_ship_ieee.exe

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <stdint.h>
#include <malloc.h>

typedef float dt_aligned_pixel_t[4];

#define DT_ALIGNED_PIXEL __attribute__((aligned(16)))
#define DT_OMP_DECLARE_SIMD(x)
#define DT_OMP_FOR(x)
#define DT_OMP_PRAGMA(x)
#define dt_omp_nontemporal(x)
#define for_each_channel(k, ...) for (int k = 0; k < 4; k++)
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define CLAMP(x, lo, hi) ((x) < (lo) ? (lo) : ((x) > (hi) ? (hi) : (x)))
#define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
#define GREEN 1
#define gboolean int
#define TRUE 1
#define FALSE 0
#define DT_RCD_TILESIZE 112
#define __restrict__ restrict
#define DT_DEBUG_ALWAYS 0
#define DT_DEBUG_PIPE 0

static inline int FC(int row, int col, const uint32_t filters)
{
  return (filters >> ((((row) << 1 & 14) + ((col) & 1)) << 1) & 3);
}
static inline int FCNxtrans(int row, int col, const uint8_t (*xtrans)[6])
{
  return xtrans[((row + 600) % 6)][((col + 600) % 6)];
}
static inline int fcol(int row, int col, const uint32_t filters, const uint8_t (*xtrans)[6])
{
  return (filters == 9u) ? FCNxtrans(row, col, xtrans) : FC(row, col, filters);
}
static inline float sqrf(const float a) { return a * a; }
static inline float interpolatef(const float a, const float b, const float c)
{
  return a * (b - c) + c;
}
static void *dt_alloc_align_float(size_t n) { return _aligned_malloc(n * sizeof(float), 64); }
static void *dt_calloc_align_float(size_t n) { return _aligned_recalloc(NULL, n, sizeof(float), 64); }
static void dt_free_align(void *p) { _aligned_free(p); }
static void dt_iop_image_copy_by_size(float *dst, const float *src, size_t w, size_t h, int ch)
{
  memcpy(dst, src, w * h * ch * sizeof(float));
}
static void dt_print(int f, const char *fmt, ...) { (void)f; (void)fmt; }

#if defined(__GNUC__)
#define MODE_NOFAST _Pragma("GCC optimize (\"no-fast-math\")")
#define MODE_FAST _Pragma("GCC optimize (\"fast-math\")")
#else
#define MODE_NOFAST
#define MODE_FAST
#endif

#include "basics.c"
#include "passthrough.c"

#ifdef PPG_IEEE
MODE_NOFAST
#else
MODE_FAST
#endif
#include "ppg.c"

#ifdef RCD_IEEE
MODE_NOFAST
#else
MODE_FAST
#endif
#include "rcd.c"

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
  if (argc < 7) { fprintf(stderr, "usage: in w h filters scaler out [method]\n"); return 2; }
  size_t n = 0;
  float *in = read_f32(argv[1], &n);
  const int w = atoi(argv[2]);
  const int h = atoi(argv[3]);
  const uint32_t filters = (uint32_t)strtoul(argv[4], NULL, 0);
  const float scaler = (float)atof(argv[5]);
  const int method = argc > 7 ? atoi(argv[7]) : 5;

  float *out = dt_alloc_align_float((size_t)w * h * 4);
  memset(out, 0, (size_t)w * h * 4 * sizeof(float));

  switch (method) {
    case 3: passthrough_monochrome(out, in, w, h); break;
    case 4: {
      const uint8_t xtrans[6][6] = { { 0 } };
      passthrough_color(out, in, w, h, filters, xtrans);
      break;
    }
    case 0: demosaic_ppg(out, in, w, h, filters, 0.0f, 100000); break;
    case 5:
    default: rcd_demosaic(out, in, w, h, filters, scaler); break;
  }

  FILE *f = fopen(argv[6], "wb");
  fwrite(out, sizeof(float), (size_t)w * h * 4, f);
  fclose(f);
  dt_free_align(out);
  free(in);
  return 0;
}
