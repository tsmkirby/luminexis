// Stage-by-stage trace harness: darktable's own demosaicing sources with `rcd.c` swapped for a
// copy that dumps each intermediate tile plane (`cref/tracepatch.py`), compiled with
// `build.ninja`'s flags.
//
//     build:  python cref/build_trace.py
//     run:    trace_ship.exe <in.f32> <w> <h> <filters> <scaler> <outdir> [tv] [th]
//
// One file per stage is written into `<outdir>`, over the full 112x112 tile scratch (56x56 for
// the half-density planes). `examples/trace.rs` writes the same names from the port, so
// `python cref/stages.py` can diff them and name the first statement that diverges.
//
// This is a measurement aid, not part of the ports tree.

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
static void *dt_alloc_align_float(size_t n) { return _aligned_recalloc(NULL, n, sizeof(float), 64); }
static void *dt_calloc_align_float(size_t n) { return _aligned_recalloc(NULL, n, sizeof(float), 64); }
static void dt_free_align(void *p) { _aligned_free(p); }
static void dt_iop_image_copy_by_size(float *dst, const float *src, size_t w, size_t h, int ch)
{
  memcpy(dst, src, w * h * ch * sizeof(float));
}
static void dt_print(int f, const char *fmt, ...) { (void)f; (void)fmt; }

// --- tracing --------------------------------------------------------------------------------
// Set by `main` before `rcd_demosaic` runs; `rcd_trace_tile` is called from the patched copy.
static const char *rcd_trace_dir = NULL;
static int rcd_trace_tv = 0, rcd_trace_th = 0;

static void rcd_trace_tile(int tv, int th, const char *name, const float *buf, size_t n)
{
  if (!rcd_trace_dir || tv != rcd_trace_tv || th != rcd_trace_th) return;
  char path[4096];
  snprintf(path, sizeof path, "%s/%s.f32", rcd_trace_dir, name);
  FILE *f = fopen(path, "wb");
  if (!f) { fprintf(stderr, "cannot write %s\n", path); return; }
  fwrite(buf, sizeof(float), n, f);
  fclose(f);
}

// One row of a plane that is rebuilt every iteration of an outer loop. `rcd.c:205`'s `bufferH` is
// declared inside step 1.2, so it cannot be dumped after the fact; this writes the row the loop
// just finished into its own place in a plane-sized file.
static void rcd_trace_row(int tv, int th, int row, const char *name, const float *buf, size_t n)
{
  if (!rcd_trace_dir || tv != rcd_trace_tv || th != rcd_trace_th) return;
  char path[4096];
  snprintf(path, sizeof path, "%s/%s.f32", rcd_trace_dir, name);
  FILE *f = fopen(path, "r+b");
  if (!f) {
    f = fopen(path, "wb");
    if (!f) { fprintf(stderr, "cannot write %s\n", path); return; }
    float zero = 0.0f;
    for (size_t i = 0; i < n * DT_RCD_TILESIZE; i++) fwrite(&zero, sizeof(float), 1, f);
  }
  fseek(f, (long)row * (long)n * 4, SEEK_SET);
  fwrite(buf, sizeof(float), n, f);
  fclose(f);
}

#include "basics.c"
#include "passthrough.c"
#include "ppg.c"
#include <rcd_trace.c>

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
  if (argc < 7) {
    fprintf(stderr, "usage: in w h filters scaler outdir [tv] [th]\n");
    return 2;
  }
  size_t n = 0;
  float *in = read_f32(argv[1], &n);
  const int w = atoi(argv[2]);
  const int h = atoi(argv[3]);
  const uint32_t filters = (uint32_t)strtoul(argv[4], NULL, 0);
  const float scaler = (float)atof(argv[5]);
  rcd_trace_dir = argv[6];
  if (argc > 7) rcd_trace_tv = atoi(argv[7]);
  if (argc > 8) rcd_trace_th = atoi(argv[8]);
  if (n < (size_t)w * h) { fprintf(stderr, "short input\n"); return 1; }

  float *out = dt_alloc_align_float((size_t)w * h * 4);
  memset(out, 0, (size_t)w * h * 4 * sizeof(float));
  rcd_demosaic(out, in, w, h, filters, scaler);

  char path[4096];
  snprintf(path, sizeof path, "%s/out.f32", rcd_trace_dir);
  FILE *f = fopen(path, "wb");
  fwrite(out, sizeof(float), (size_t)w * h * 4, f);
  fclose(f);
  dt_free_align(out);
  free(in);
  return 0;
}
