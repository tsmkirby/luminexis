// Probe harness with runtime control of the SSE flush-to-zero and denormals-are-zero bits.
//
// `-ffast-math` links `crtfastmath.o`, which sets MXCSR bit 15 (FTZ) and bit 6 (DAZ) before
// `main`. The shipped `libdemosaic.dll` does not have its own CRT, so its floating point runs
// under whatever the host process set - which is why the capture's behaviour at denormals is a
// question, not an assumption. `MXCSR=off` clears both bits, `MXCSR=on` sets both, and unset
// leaves the CRT's choice alone.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <stdint.h>
#include <malloc.h>
#include <xmmintrin.h>

typedef float dt_aligned_pixel_t[4];

#define DT_ALIGNED_PIXEL __attribute__((aligned(16)))
#define DT_OMP_STRINGIFY(...) #__VA_ARGS__
#define DT_OMP_PRAGMA(...) _Pragma(DT_OMP_STRINGIFY(omp __VA_ARGS__))
#define DT_OMP_DECLARE_SIMD(clauses) DT_OMP_PRAGMA(declare simd clauses)
#define DT_OMP_FOR(clauses)
#define DT_OMP_FOR_SIMD(clauses)
#define dt_omp_nontemporal(...)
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
static inline float sqrf(const float a)
{
  return a * a;
}
static inline float interpolatef(const float a, const float b, const float c)
{
  return a * (b - c) + c;
}
static void *dt_alloc_align_float(size_t n)
{
  return _aligned_malloc(n * sizeof(float), 64);
}
static void *dt_calloc_align_float(size_t n)
{
  return _aligned_recalloc(NULL, n, sizeof(float), 64);
}
static void dt_free_align(void *p)
{
  _aligned_free(p);
}
static void dt_iop_image_copy_by_size(float *dst, const float *src, size_t w, size_t h, int ch)
{
  memcpy(dst, src, w * h * ch * sizeof(float));
}
static void dt_print(int f, const char *fmt, ...)
{
  (void)f;
  (void)fmt;
}

#include BASICS_FILE
#include PASSTHROUGH_FILE
#include PPG_FILE
#include RCD_FILE

static float *read_f32(const char *path, size_t *n)
{
  FILE *f = fopen(path, "rb");
  if (!f) {
    fprintf(stderr, "open %s\n", path);
    exit(1);
  }
  fseek(f, 0, SEEK_END);
  long len = ftell(f);
  fseek(f, 0, SEEK_SET);
  float *p = malloc(len);
  if (fread(p, 1, len, f) != (size_t)len) {
    fprintf(stderr, "read %s\n", path);
    exit(1);
  }
  fclose(f);
  *n = len / 4;
  return p;
}

int main(int argc, char **argv)
{
  if (argc < 7) {
    fprintf(stderr, "usage: in w h filters scaler out [method]\n");
    return 2;
  }
  const char *mode = getenv("MXCSR");
  unsigned int csr = _mm_getcsr();
  if (mode && !strcmp(mode, "off")) csr &= ~0x8040u;
  else if (mode && !strcmp(mode, "on")) csr |= 0x8040u;
  _mm_setcsr(csr);
  if (getenv("MXCSR_SHOW")) fprintf(stderr, "MXCSR=0x%08x\n", _mm_getcsr());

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
    case 3:
      passthrough_monochrome(out, in, w, h);
      break;
    case 4: {
      const uint8_t xtrans[6][6] = { { 0 } };
      passthrough_color(out, in, w, h, filters, xtrans);
      break;
    }
    case 0:
      demosaic_ppg(out, in, w, h, filters, 0.0f, 100000);
      break;
    case 5:
    default:
      rcd_demosaic(out, in, w, h, filters, scaler);
      break;
  }

  FILE *f = fopen(argv[6], "wb");
  fwrite(out, sizeof(float), (size_t)w * h * 4, f);
  fclose(f);
  dt_free_align(out);
  free(in);
  return 0;
}
