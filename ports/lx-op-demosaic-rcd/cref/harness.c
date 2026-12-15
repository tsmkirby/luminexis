// Standalone harness: the real darktable 5.6.2 demosaic C sources, compiled with the flags
// the shipped plugin used, driven from the captured fixture buffers.
//
// Not part of the ports tree; a measurement aid for docs/tasks/P4-30-result.md.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <stdint.h>
#include <malloc.h>

typedef float dt_aligned_pixel_t[4];

#define DT_ALIGNED_PIXEL __attribute__((aligned(16)))
#define DT_OMP_DECLARE_SIMD(x)
// `DT_OMP_FOR` is OpenMP in darktable's build. Compiling it away makes PPG's passes serial, which
// is what the port does; defining `DT_HARNESS_OMP` instead runs them in parallel the way the
// capture did, so the two can be told apart. The clause argument is dropped: the rows a pass
// visits are unchanged, and `collapse` only affects which threads get which iteration.
#ifdef DT_HARNESS_OMP
#define DT_OMP_FOR(x) _Pragma("omp parallel for")
#else
#define DT_OMP_FOR(x)
#endif
#define DT_OMP_PRAGMA(x) _Pragma(#x)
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

// develop/imageop_math.h:153, the dcraw CFA id of a global pixel.
static inline int FC(int row, int col, const uint32_t filters)
{
  return (filters >> ((((row) << 1 & 14) + ((col) & 1)) << 1) & 3);
}

// develop/imageop_math.h:196, which demosaic_box3 needs even though its RCD caller does not.
static inline int FCNxtrans(int row, int col, const uint8_t (*xtrans)[6])
{
  return xtrans[((row + 600) % 6)][((col + 600) % 6)];
}

// develop/imageop_math.h:211, which passthrough_color uses.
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
#ifdef DT_HARNESS_ZERO_SCRATCH
  // The shipped object's `PQ_Dir`, `P_CDiff_Hpf` and `Q_CDiff_Hpf` are allocated and never
  // cleared (rcd.c:139-145), and a partial tile's step 4.1 reads one row above and below what
  // step 4.0 wrote (docs/tasks/P4-30-result.md §4). Their contents are therefore whatever the
  // allocator handed back - a property of the process's heap history, not of the input. Asking
  // for zeroed memory makes the answer a function of the input, which is what the port does and
  // what a committed digest table needs.
  return _aligned_recalloc(NULL, n, sizeof(float), 64);
#else
  return _aligned_malloc(n * sizeof(float), 64);
#endif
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

#include "basics.c"
#include "passthrough.c"
#include "ppg.c"
#include "rcd.c"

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
  // harness <in.f32> <w> <h> <filters> <scaler> <out.f32> [method]
  if (argc < 7) {
    fprintf(stderr, "usage: in w h filters scaler out [method]\n");
    return 2;
  }
  size_t n = 0;
  float *in = read_f32(argv[1], &n);
  const int w = atoi(argv[2]);
  const int h = atoi(argv[3]);
  const uint32_t filters = (uint32_t)strtoul(argv[4], NULL, 0);
  const float scaler = (float)atof(argv[5]);
  const int method = argc > 7 ? atoi(argv[7]) : 5;
  if (n < (size_t)w * h) {
    fprintf(stderr, "short input: %zu < %d\n", n, w * h);
    return 1;
  }

  float *out = dt_alloc_align_float((size_t)w * h * 4);
  // darktable hands the module a zeroed buffer (dt_iop_image_alloc, DM:761), so the lanes the
  // algorithms never write hold zero - and so do the partial-tile scratch reads.
  memset(out, 0, (size_t)w * h * 4 * sizeof(float));

  // The same dispatch `process` takes (DM:839-876), for the methods this harness serves.
  switch (method) {
    case 3: // DT_IOP_DEMOSAIC_PASSTHROUGH_MONOCHROME
      passthrough_monochrome(out, in, w, h);
      break;
    case 4: { // DT_IOP_DEMOSAIC_PASSTHROUGH_COLOR
      const uint8_t xtrans[6][6] = { { 0 } };
      passthrough_color(out, in, w, h, filters, xtrans);
      break;
    }
    case 0: // DT_IOP_DEMOSAIC_PPG
      demosaic_ppg(out, in, w, h, filters, 0.0f, 100000);
      break;
    case 5: // DT_IOP_DEMOSAIC_RCD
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
