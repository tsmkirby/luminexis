/* Test-only wrappers around the shipped demosaic object. */
#include <stdint.h>
#include <math.h>
#include <string.h>
#include <windows.h>

void demosaic_ppg(float *, const float *, int, int, uint32_t, float, int);
void rcd_demosaic(float *, const float *, int, int, uint32_t, float);
void amaze_demosaic(const float *, float *, int, int, uint32_t, float);
void lmmse_demosaic(float *, const float *, int, int, uint32_t, int, float);
extern float *lmmse_gamma_in, *lmmse_gamma_out;
void vng_interpolate(float *, const float *, int, int, uint32_t, const uint8_t (*)[6], int);
void GOMP_parallel(void (*)(void *), void *, unsigned, unsigned);
extern void mono_worker(void *) __asm__("passthrough_monochrome._omp_fn.0");
extern void color_worker(void *) __asm__("passthrough_color._omp_fn.0");
extern void smooth_worker(void *) __asm__("color_smoothing._omp_fn.0");
extern void dual_mask_worker(void *) __asm__("dual_demosaic._omp_fn.0");
extern void dual_blend_worker(void *) __asm__("dual_demosaic._omp_fn.1");

void dt_iop_image_copy(float *out, const float *in, size_t count)
{
  memcpy(out, in, count * sizeof(float));
}

static void blend_dual(float *out, const float *in, int w, int h,
                       uint32_t filters, float threshold, int wb, int show_mask)
{
  if(threshold <= 0.0f && !show_mask) return;
  HMODULE dll = GetModuleHandleW(L"libdarktable.dll");
  if(!dll) abort();
  float *(*scharr)(void *, float *, int, int, int) = (void *)GetProcAddress(dll, "dt_masks_calc_scharr_mask");
  void (*detail)(float *, float *, size_t, float, int) = (void *)GetProcAddress(dll, "dt_masks_calc_detail_blend");
  void (*blur)(float *, float *, int, int, float, float, float, int) = (void *)GetProcAddress(dll, "dt_gaussian_fast_blur");
  void (*free_align)(void *) = (void *)GetProcAddress(dll, "dt_free_align");
  if(!scharr || !detail || !blur || !free_align) abort();

  struct { unsigned char prefix[0xf0]; int enabled; unsigned char pad[12]; float rgb[3]; }
      pipe = {{0}, wb, {0}, {2.2f, 1.0f, 1.6f}};
  const size_t n = (size_t)w * h;
  float *mask = scharr(&pipe, out, w, h, 1);
  float *temp = _aligned_malloc(n * sizeof(float), 64);
  if(!mask || !temp) abort();
  detail(mask, temp, n, 0.005f * powf(threshold, 1.1f), 1);
  blur(temp, mask, w, h, 2.0f, 0.0f, 1.0f, 1);
  if(show_mask)
  {
    struct { float *out; size_t count; float *mask; } ctx = {out, n, mask};
    GOMP_parallel(dual_mask_worker, &ctx, 0, 0);
  }
  else
  {
    float *low = _aligned_malloc(n * 4 * sizeof(float), 64);
    if(!low) abort();
    vng_interpolate(low, in, w, h, filters, 0, 1);
    for(int pass = 0; pass < 2; ++pass)
      for(int channel = 0; channel < 3; channel += 2)
      {
        for(size_t i = 0; i < n; ++i) low[i * 4 + 3] = low[i * 4 + channel];
        struct { float *out; int width, height, stride, channel; }
            smooth = {low, w, h, w * 4, channel};
        GOMP_parallel(smooth_worker, &smooth, 0, 0);
      }
    struct { float *out; size_t count; float *mask; float *low; } ctx = {out, n, mask, low};
    GOMP_parallel(dual_blend_worker, &ctx, 0, 0);
    _aligned_free(low);
  }
  free_align(mask);
  _aligned_free(temp);
}

__declspec(dllexport) void bayer_dual(float *out, const float *in, int w, int h,
                                     uint32_t filters, float threshold, int wb, int show_mask)
{
  rcd_demosaic(out, in, w, h, filters, 1.0f);
  blend_dual(out, in, w, h, filters, threshold, wb, show_mask);
}

__declspec(dllexport) void bayer_amaze_dual(float *out, const float *in, int w, int h,
                                           uint32_t filters, float clip, float threshold,
                                           int wb, int show_mask)
{
  amaze_demosaic(in, out, w, h, filters, clip);
  blend_dual(out, in, w, h, filters, threshold, wb, show_mask);
}

__declspec(dllexport) void bayer_lmmse(float *out, const float *in, int w, int h,
                                      uint32_t filters, int refine, float scaler)
{
  lmmse_demosaic(out, in, w, h, filters, refine, scaler);
}

__declspec(dllexport) int bayer_lmmse_tables(float *forward, float *inverse)
{
  if(!lmmse_gamma_in || !lmmse_gamma_out) return 0;
  memcpy(forward, lmmse_gamma_in, 65536 * sizeof(float));
  memcpy(inverse, lmmse_gamma_out, 65536 * sizeof(float));
  return 1;
}

/* The worker argument layouts are shared with the X-Trans shipped driver. */
__declspec(dllexport) void bayer_full(float *out, const float *in, int w, int h,
                                     uint32_t filters, int mode, float median)
{
  if(mode == 0)
    demosaic_ppg(out, in, w, h, filters, median, 100000);
  else if(mode == 2 || mode == -2)
    vng_interpolate(out, in, w, h, filters, 0, mode == -2);
  else if(mode == 3)
  {
    struct { float *out; const float *in; int width, height; } args = {out, in, w, h};
    GOMP_parallel(mono_worker, &args, 0, 0);
  }
  else if(mode == 4)
  {
    struct { float *out; const float *in; const uint8_t (*cfa)[6];
             int width, height; uint32_t filters; } args = {out, in, 0, w, h, filters};
    GOMP_parallel(color_worker, &args, 0, 0);
  }
}
