
// Driver for the shipped object: exactly the call `iop/demosaic.c`'s `process` makes.
//
// `process` allocates its output with `dt_iop_image_alloc`, which zeroes it (DM:761), and
// `rcd_demosaic` writes PPG's result over all four lanes before RCD's tiles overwrite their
// interiors - so the zeroing matters for the lanes neither pass writes, and is done here.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <malloc.h>
#include <stdint.h>

void rcd_demosaic(float *out, const float *in, int width, int height, uint32_t filters,
                  float scaler);
void demosaic_ppg(float *out, const float *in, int width, int height, uint32_t filters,
                  float scaler, int median_thrs);

static float *read_f32(const char *path, long *n)
{
  FILE *f = fopen(path, "rb");
  if (!f) { fprintf(stderr, "open %s\n", path); exit(1); }
  fseek(f, 0, SEEK_END);
  long len = ftell(f);
  fseek(f, 0, SEEK_SET);
  float *p = _aligned_malloc((size_t)len, 64);
  if (fread(p, 1, (size_t)len, f) != (size_t)len) { fprintf(stderr, "read %s\n", path); exit(1); }
  fclose(f);
  *n = len / 4;
  return p;
}

int main(int argc, char **argv)
{
  if (argc < 7) { fprintf(stderr, "usage: in w h filters scaler out [method]\n"); return 2; }
  long n = 0;
  float *in = read_f32(argv[1], &n);
  const int w = atoi(argv[2]), h = atoi(argv[3]);
  const uint32_t filters = (uint32_t)strtoul(argv[4], NULL, 0);
  const float scaler = (float)atof(argv[5]);
  const int method = argc > 7 ? atoi(argv[7]) : 5;
  if (n < (long)w * h) { fprintf(stderr, "short input: %ld < %d\n", n, w * h); return 1; }

  float *out = _aligned_malloc((size_t)w * h * 4 * sizeof(float), 64);
  memset(out, 0, (size_t)w * h * 4 * sizeof(float));
  if (method == 0)
    demosaic_ppg(out, in, w, h, filters, 0.0f, 100000);
  else
    rcd_demosaic(out, in, w, h, filters, scaler);

  FILE *f = fopen(argv[6], "wb");
  fwrite(out, sizeof(float), (size_t)w * h * 4, f);
  fclose(f);
  _aligned_free(out);
  _aligned_free(in);
  return 0;
}
