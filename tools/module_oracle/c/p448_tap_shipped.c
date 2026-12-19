/* P4-48 tap, shipped entries: every function here calls the SHIPPED libdarktable
   (dt_gaussian_*, dt_bilateral_*, local_laplacian_internal, eaw_decompose_and_synthesize,
   interpolate_set/interpolate_val). Nothing here re-implements an algorithm, so the
   numbers it returns are the shipped object's own - which is the whole point of an
   oracle tap. The two stages the shipped code does not expose live in
   p448_tap_replica.c, and the harness validates each of those against the module's
   process() output before any fixture uses it.
   SPDX-License-Identifier: GPL-3.0-or-later */
/* opencl.h first: dwt.h declares cl_mem-typed entry points and relies on the
   caller having included the OpenCL headers, exactly as common/eaw.c does. */
#include "common/darktable.h"
#include "common/opencl.h"
#include "common/bilateral.h"
#include "common/curve_tools.h"
#include "common/dwt.h"
#include "common/eaw.h"
#include "common/gaussian.h"
#include "common/imagebuf.h"
#include "common/locallaplacian.h"
#include "common/math.h"
#include "develop/imageop.h"

#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* The struct offsets this file reads, pinned against the shipped headers. */
_Static_assert(sizeof(dt_gaussian_t) == 48, "dt_gaussian_t layout");
_Static_assert(offsetof(dt_gaussian_t, buf) == 40, "dt_gaussian_t buf offset");
_Static_assert(offsetof(dt_gaussian_t, sigma) == 12, "dt_gaussian_t sigma offset");
_Static_assert(offsetof(dt_bilateral_t, sigma_s) == 44, "dt_bilateral_t sigma_s offset");
_Static_assert(offsetof(dt_bilateral_t, buf) == 64, "dt_bilateral_t buf offset (aligned member)");
_Static_assert(sizeof(CurveAnchorPoint) == 8, "CurveAnchorPoint is two floats");

/* ---- recursive Gaussian ------------------------------------------------ */

/* The coefficients the requested sigma produces. `_compute_gauss_params` is static
   inside gaussian.c, so this is its arithmetic transcribed from
   common/gaussian.c:29-88; the harness proves it by requiring p448_gauss_run()'s
   output to equal the shipped dt_gaussian_blur_4c()'s for every order and sigma a
   case uses, so a coefficient that drifted cannot survive.
   out[0..11] sigma, alpha, e, e2, a0, a1, a2, a3, b1, b2, coefp, coefn;
   out[12] = 1 when the order-2 denominator 2*alpha*e is zero,
   out[13] = 1 when the order-0 denominator 1+2*alpha*e-e2 is zero,
   out[14] = 1 when expf(-alpha) underflowed to exactly zero. */
__declspec(dllexport) int p448_gauss_coeffs(float sigma, int order, float *out)
{
  if(!out) return -1;
  const float alpha = 1.695f / sigma;
  const float ema = expf(-alpha);
  const float ema2 = expf(-2.0f * alpha);
  const float b1 = -2.0f * ema;
  const float b2 = ema2;
  float a0 = 0.0f, a1 = 0.0f, a2 = 0.0f, a3 = 0.0f;
  const float den2 = 2.0f * alpha * ema;
  const float den0 = 1.0f + den2 - ema2;
  switch(order)
  {
    case DT_IOP_GAUSSIAN_ONE:
      a0 = (1.0f - ema) * (1.0f - ema);
      a1 = 0.0f;
      a2 = -a0;
      a3 = 0.0f;
      break;
    case DT_IOP_GAUSSIAN_TWO:
    {
      const float k = -(ema2 - 1.0f) / den2;
      float kn = -2.0f * (-1.0f + (3.0f * ema) - (3.0f * ema * ema) + (ema * ema * ema));
      kn /= ((3.0f * ema) + 1.0f + (3.0f * ema * ema) + (ema * ema * ema));
      a0 = kn;
      a1 = -kn * (1.0f + (k * alpha)) * ema;
      a2 = kn * (1.0f - (k * alpha)) * ema;
      a3 = -kn * ema2;
    }
    break;
    default:
    case DT_IOP_GAUSSIAN_ZERO:
    {
      const float k = (1.0f - ema) * (1.0f - ema) / den0;
      a0 = k;
      a1 = k * (alpha - 1.0f) * ema;
      a2 = k * (alpha + 1.0f) * ema;
      a3 = -k * ema2;
    }
  }
  out[0] = sigma;
  out[1] = alpha;
  out[2] = ema;
  out[3] = ema2;
  out[4] = a0;
  out[5] = a1;
  out[6] = a2;
  out[7] = a3;
  out[8] = b1;
  out[9] = b2;
  out[10] = (a0 + a1) / (1.0f + b1 + b2);
  out[11] = (a2 + a3) / (1.0f + b1 + b2);
  out[12] = (order == DT_IOP_GAUSSIAN_TWO && den2 == 0.0f) ? 1.f : 0.f;
  out[13] = (order != DT_IOP_GAUSSIAN_TWO && den0 == 0.0f) ? 1.f : 0.f;
  out[14] = ema == 0.0f ? 1.f : 0.f;
  return 0;
}

/* The shipped blur, with its vertical pass captured: gaussian.c keeps the vertical
   result in `g->buf` and the horizontal pass then reads it into `out`
   (gaussian.c:371-500), so copying `g->buf` immediately after the call is that tap.
   Returns 1 when the helper's own allocation failed - the path that leaves
   shadhi's output untouched (shadhi.c:381-384). */
__declspec(dllexport) int p448_gauss_run(const float *in, int w, int h, const float *max4,
                                        const float *min4, float sigma, int order, float *vert,
                                        float *out)
{
  if(!in || !out || !max4 || !min4 || w <= 0 || h <= 0) return -1;
  dt_gaussian_t *g = dt_gaussian_init(w, h, 4, max4, min4, sigma, order);
  if(!g) return 1;
  dt_gaussian_blur_4c(g, in, out);
  if(vert) memcpy(vert, g->buf, sizeof(float) * 4 * (size_t)w * (size_t)h);
  dt_gaussian_free(g);
  return 0;
}

/* ---- bilateral grid geometry and the full shipped pipeline ------------- */

/* The grid the module would allocate, without allocating it.
   info[0] size_x, [1] size_y, [2] size_z, [3] width, [4] height,
   [5] sigma_s requested, [6] sigma_s effective, [7] sigma_s_inv,
   [8] sigma_r requested (L_range is 100), [9] sigma_r effective, [10] sigma_r_inv,
   [11] X*Y*Z cells, [12] cells incl. every thread slice, [13] numslices,
   [14] sliceheight, [15] slicerows.
   dt_get_num_threads() is 0 before dt_init(), and the splat divides by it, so the
   slice fields report 0 rather than a count the splat never had. */
__declspec(dllexport) int p448_grid_size(int w, int h, float sigma_s, float sigma_r, float *info,
                                        int ninfo)
{
  if(!info || ninfo < 16 || w <= 0 || h <= 0) return -1;
  dt_bilateral_t b;
  memset(&b, 0, sizeof b);
  dt_bilateral_grid_size(&b, w, h, 100.0f, sigma_s, sigma_r);
  const int nthreads = (int)dt_get_num_threads();
  info[0] = (float)b.size_x;
  info[1] = (float)b.size_y;
  info[2] = (float)b.size_z;
  info[3] = (float)w;
  info[4] = (float)h;
  info[5] = sigma_s;
  info[6] = b.sigma_s;
  info[7] = b.sigma_s_inv;
  info[8] = 100.0f;
  info[9] = b.sigma_r;
  info[10] = b.sigma_r_inv;
  info[11] = (float)(b.size_x * b.size_y * b.size_z);
  info[12] = 0.f;
  info[13] = (float)nthreads;
  info[14] = 0.f;
  info[15] = 0.f;
  if(nthreads > 0)
  {
    const int sliceheight = (h + nthreads - 1) / nthreads;
    const int slicerows = ((int)b.size_y + nthreads - 1) / nthreads + 2;
    info[12] = (float)(b.size_x * b.size_z * (size_t)nthreads * (size_t)slicerows);
    info[14] = (float)sliceheight;
    info[15] = (float)slicerows;
  }
  return 0;
}

/* The full shipped pipeline (splat -> dt_bilateral_blur -> slice) with the merged
   grid and the slice both captured. info[0] 2 when the grid fits `cap`, 1 when it
   does not, 0 when the allocation failed. */
__declspec(dllexport) int p448_bilateral_shipped(const float *in, int w, int h, float sigma_s,
                                                 float sigma_r, float detail, float *grid_out,
                                                 float *slice_out, size_t cap, float *info,
                                                 int ninfo)
{
  if(!in || !slice_out || w <= 0 || h <= 0) return -1;
  if((int)dt_get_num_threads() <= 0) return -2;
  dt_bilateral_t *b = dt_bilateral_init(w, h, sigma_s, sigma_r);
  if(!b)
  {
    if(info && ninfo > 0) info[0] = 0.f;
    return 1;
  }
  const size_t cells = b->size_x * b->size_y * b->size_z;
  if(info)
  {
    if(ninfo > 0) info[0] = cells <= cap ? 2.f : 1.f;
    if(ninfo > 1) info[1] = (float)cells;
    if(ninfo > 2) info[2] = (float)b->sigma_s;
    if(ninfo > 3) info[3] = (float)b->sigma_r;
  }
  dt_bilateral_splat(b, in);
  dt_bilateral_blur(b);
  if(cells <= cap && grid_out) memcpy(grid_out, b->buf, sizeof(float) * cells);
  dt_bilateral_slice(b, in, slice_out, detail);
  dt_bilateral_free(b);
  return 0;
}

/* ---- local Laplacian --------------------------------------------------- */

static int p448_dl(int size, int level)
{
  for(int l = 0; l < level; l++) size = (size - 1) / 2 + 1;
  return size;
}

/* Level geometry, so a caller can size its buffers first. info[0] num_levels,
   [1] last_level, [2] max_supp, [3] padded_w, [4] padded_h, [5] level-0 cells.
   Returns 1 for a tiny image, where the helper returns before writing. */
__declspec(dllexport) int p448_ll_info(int wd, int ht, float *info, int ninfo)
{
  if(!info || ninfo < 6) return -1;
  for(int i = 0; i < 6; i++) info[i] = 0.f;
  if(wd <= 1 || ht <= 1)
  {
    info[1] = -1.f;
    return 1;
  }
  const int num_levels = MIN(30, 31 - __builtin_clz(MIN(wd, ht)));
  const int last_level = num_levels - 1;
  const int max_supp = 1 << last_level;
  const int w = 2 * max_supp + wd;
  const int h = 2 * max_supp + ht;
  info[0] = (float)num_levels;
  info[1] = (float)last_level;
  info[2] = (float)max_supp;
  info[3] = (float)w;
  info[4] = (float)h;
  info[5] = (float)((size_t)w * (size_t)h);
  return 0;
}

/* The shipped local_laplacian_internal() in boundary mode 1 - the mode that retains
   the padded input and the reconstructed pyramid (locallaplacian.c:568-577). The
   retained planes ARE the per-level tap bilat.md asks for, coming from the shipped
   object rather than a re-derivation.
   `levels` receives the planes dl(padded,0)..dl(padded,last) concatenated (the L
   channel only, as the helper keeps them), `pad0` the padded input.
   info[0] levels written, [1] 1 when the helper returned early for a tiny image,
   [2] num_levels, [3] max_supp, [4] padded_w, [5] padded_h, [6..] each level's cells.
   Returns 2 when `levels` is too small. */
__declspec(dllexport) int p448_ll_taps(const float *in, int wd, int ht, float midtone,
                                       float shadows, float highlights, float clarity, float *out,
                                       float *pad0, float *levels, size_t levels_cap, float *info,
                                       int ninfo)
{
  if(!in || !out) return -1;
  if(info)
    for(int i = 0; i < ninfo; i++) info[i] = 0.f;
  if(wd <= 1 || ht <= 1)
  {
    if(info && ninfo > 1) info[1] = 1.f;
    return 0;
  }
  const int num_levels = MIN(30, 31 - __builtin_clz(MIN(wd, ht)));
  const int max_supp = 1 << (num_levels - 1);
  const int w = 2 * max_supp + wd;
  const int h = 2 * max_supp + ht;
  size_t need = 0;
  for(int l = 0; l < num_levels; l++)
    need += (size_t)p448_dl(w, l) * (size_t)p448_dl(h, l);
  if(info)
  {
    if(ninfo > 0) info[0] = levels_cap < need ? 0.f : (float)num_levels;
    if(ninfo > 2) info[2] = (float)num_levels;
    if(ninfo > 3) info[3] = (float)max_supp;
    if(ninfo > 4) info[4] = (float)w;
    if(ninfo > 5) info[5] = (float)h;
    for(int l = 0; l < num_levels && 6 + l < ninfo; l++)
      info[6 + l] = (float)((size_t)p448_dl(w, l) * (size_t)p448_dl(h, l));
  }
  if(levels_cap < need) return 2;

  local_laplacian_boundary_t b;
  memset(&b, 0, sizeof b);
  b.mode = 1;
  local_laplacian_internal(in, out, wd, ht, midtone, shadows, highlights, clarity, &b);
  if(b.pad0 && pad0) memcpy(pad0, b.pad0, sizeof(float) * (size_t)b.pwd * (size_t)b.pht);
  if(levels && b.num_levels > 0)
  {
    size_t off = 0;
    const int nl = b.num_levels < num_levels ? b.num_levels : num_levels;
    for(int l = 0; l < nl; l++)
    {
      const size_t n = (size_t)p448_dl(w, l) * (size_t)p448_dl(h, l);
      if(b.output[l] && off + n <= levels_cap) memcpy(levels + off, b.output[l], sizeof(float) * n);
      off += n;
    }
  }
  local_laplacian_boundary_free(&b);
  return 0;
}

/* The two memory estimators the module's tiling callback reports. */
__declspec(dllexport) int p448_ll_memory(int width, int height, double *out, int n)
{
  if(!out || n < 2) return -1;
  out[0] = (double)local_laplacian_memory_use(width, height);
  out[1] = (double)local_laplacian_singlebuffer_size(width, height);
  return 0;
}

/* ---- EAW worker -------------------------------------------------------- */

/* The shipped eaw_decompose_and_synthesize(): a real base and a real per-scale
   detail. `accum` is the caller's accumulator (zeroed for a detail tap). */
__declspec(dllexport) int p448_eaw_shipped(const float *in, float *coarse, float *accum, int w,
                                           int h, int scale, float sharpen, const float *thr4,
                                           const float *boost4)
{
  if(!in || !coarse || !accum || !thr4 || !boost4 || w <= 0 || h <= 0 || scale < 0) return -1;
  dt_aligned_pixel_t thr, boost;
  for(int k = 0; k < 4; k++)
  {
    thr[k] = thr4[k];
    boost[k] = boost4[k];
  }
  eaw_decompose_and_synthesize(coarse, in, accum, scale, sharpen, thr, boost, w, h);
  return 0;
}

/* The row permutation the worker visits rows in (dwt.h:87-98, a header inline). */
__declspec(dllexport) int p448_eaw_rows(int height, int stride, int *out, int n)
{
  if(!out || n < height || height <= 0 || stride <= 0) return -1;
  for(int r = 0; r < height; r++) out[r] = dwt_interleave_rows(r, height, stride);
  return 0;
}

/* dt_draw_curve_calc_value (gui/draw.h:463-481) through the shipped exported
   interpolate_set/interpolate_val pair.  Two values come back for each probe: the
   interpolator's own output, and the clamped value dt_draw_curve_calc_value
   returns - the curve's box is dt_draw_curve_new(0.0, 1.0, CATMULL_ROM)
   (atrous.c:705), so the clamp is MIN(MAX(v, 0), 1). */
static float p448_curve_raw(const float *xa, const float *ya, int n, float t)
{
  float x[6], y[6];
  const int m = n < 6 ? n : 6;
  for(int i = 0; i < m; i++)
  {
    x[i] = xa[i];
    y[i] = ya[i];
  }
  float *ypp = interpolate_set(m, x, y, CATMULL_ROM);
  if(!ypp) return 0.0f;
  const float v = interpolate_val(m, x, t, y, ypp, CATMULL_ROM);
  free(ypp);
  return v;
}

static float p448_curve_value(const float *xa, const float *ya, int n, float t)
{
  return MIN(MAX(p448_curve_raw(xa, ya, n, t), 0.0f), 1.0f);
}

/* iop/atrous.c:process_wavelets (atrous.c:317-346), transcribed: the output is
   cleared, each scale's detail is synthesised in place with the shipped
   eaw_decompose_and_synthesize over a ping-pong pair of scratch buffers, and the
   residue is added by the source's own final loop.  `boost`/`thr` are `nscale`
   blocks of four floats and `sharp` `nscale` floats, exactly as p448_atrous_scales
   returns them.  The harness requires this to reproduce the module's own process()
   output bit for bit, which is what proves the transcribed get_scales.
   info[0] the scale count used, [1] the residue-add thread cap the source applies. */
__declspec(dllexport) int p448_atrous_pipeline(const float *in, float *out, int w, int h, int nscale,
                                               const float *boost, const float *thr,
                                               const float *sharp, float *info, int ninfo)
{
  if(!in || !out || !boost || !thr || !sharp || w <= 0 || h <= 0 || nscale < 0) return -1;
  const size_t cells = (size_t)4 * (size_t)w * (size_t)h;
  float *tmp = dt_alloc_align_float(cells);
  float *tmp2 = dt_alloc_align_float(cells);
  if(!tmp || !tmp2)
  {
    dt_free_align(tmp);
    dt_free_align(tmp2);
    return 1;
  }
  dt_iop_image_fill(out, 0.0f, w, h, 4);
  float *buf1 = (float *)in;
  float *buf2 = tmp;
  for(int scale = 0; scale < nscale; scale++)
  {
    dt_aligned_pixel_t b, t;
    for(int k = 0; k < 4; k++)
    {
      b[k] = boost[4 * scale + k];
      t[k] = thr[4 * scale + k];
    }
    eaw_decompose_and_synthesize(buf2, buf1, out, scale, sharp[scale], t, b, w, h);
    if(scale == 0) buf1 = tmp2;
    float *buf3 = buf2;
    buf2 = buf1;
    buf1 = buf3;
  }
  for(size_t k = 0; k < cells; k++) out[k] += buf1[k];
  dt_free_align(tmp);
  dt_free_align(tmp2);
  if(info)
  {
    if(ninfo > 0) info[0] = (float)nscale;
    if(ninfo > 1) info[1] = (float)MIN(dt_get_num_threads(), 16);
  }
  return 0;
}

/* iop/atrous.c:_apply_mix (657-669) and the per-scale array block of get_scales
   (246-266), transcribed, with the curve evaluation done by the shipped
   interpolate_set/interpolate_val pair above.  `raw` and `defaults` hold the case's
   own x/y anchors for the five curves of six bands, interleaved as
   x[ch][k], y[ch][k] (60 floats each); the mixed anchors commit_params would store
   are computed here and written to `mixed` in the same layout.
   `out` receives 6 floats per scale i (i < 8): t, boost[0], boost[1], thr[0],
   thr[1], sharp.  info[0] the scale count, [1] the ROI cap term, [2] i0,
   [3] supp0, [4] the scale ratio, [5] the octaves commit_params would store. */
__declspec(dllexport) int p448_atrous_scales(const float *raw, const float *defaults, float mixv,
                                             float roi_scale, float iscale, int buf_w, int buf_h,
                                             int roi_w, int roi_h, float *out, float *mixed,
                                             float *info, int ninfo)
{
  if(!raw || !defaults || !out || !mixed) return -1;
  if(roi_scale <= 0.0f || iscale <= 0.0f) return -2;
  float mx[5][6], my[5][6];
  for(int ch = 0; ch < 5; ch++)
    for(int k = 0; k < 6; k++)
    {
      const float x = raw[(ch * 6 + k) * 2 + 0];
      const float y = raw[(ch * 6 + k) * 2 + 1];
      const float dx = defaults[(ch * 6 + k) * 2 + 0];
      const float dy = defaults[(ch * 6 + k) * 2 + 1];
      mx[ch][k] = fminf(1.0f, fmaxf(0.0f, x + (mixv - 1.0f) * (x - dx)));
      my[ch][k] = fminf(1.0f, fmaxf(0.0f, y + (mixv - 1.0f) * (y - dy)));
      mixed[(ch * 6 + k) * 2 + 0] = mx[ch][k];
      mixed[(ch * 6 + k) * 2 + 1] = my[ch][k];
    }
  const float scale = roi_scale / iscale;
  const float supp0 = MIN(2 * (2 << 7) + 1, MAX((float)buf_h * iscale, (float)buf_w * iscale) * 0.2f);
  const float i0 = dt_log2f((supp0 - 1.0f) * .5f);
  int i = 0;
  for(; i < 8; i++)
  {
    const float supp = 2 * (2 << i) + 1;
    const float supp_in = supp * (1.0f / scale);
    const float i_in = dt_log2f((supp_in - 1) * .5f) - 1.0f;
    const float t = 1.0f - (i_in + .5f) / i0;
    float *r = out + 6 * i;
    r[0] = t;
    const float bl = 2.0f * p448_curve_value(mx[0], my[0], 6, t);
    const float bc = 2.0f * p448_curve_value(mx[1], my[1], 6, t);
    r[1] = bl * bl;
    r[2] = bc * bc;
    r[3] = powf(2.0f, -7.0f * (1.0f - t)) * 10.0f * p448_curve_value(mx[3], my[3], 6, t);
    r[4] = powf(2.0f, -7.0f * (1.0f - t)) * 20.0f * p448_curve_value(mx[4], my[4], 6, t);
    r[5] = 0.0025f * p448_curve_value(mx[2], my[2], 6, t);
    if(t < 0.0f) break;
  }
  const int max_scale_roi = (int)floorf(dt_log2f((float)MIN(roi_w, roi_h))) - 2;
  if(info)
  {
    if(ninfo > 0) info[0] = (float)MIN(max_scale_roi, i);
    if(ninfo > 1) info[1] = (float)max_scale_roi;
    if(ninfo > 2) info[2] = i0;
    if(ninfo > 3) info[3] = supp0;
    if(ninfo > 4) info[4] = scale;
    int k = (int)MIN((float)buf_w * iscale, (float)buf_h * iscale);
    int l = 0;
    for(; k; k >>= 1) l++;
    if(ninfo > 5) info[5] = (float)MIN(6, l);
  }
  return 0;
}

/* ---- Catmull-Rom ------------------------------------------------------- */

/* dt_draw_curve_calc_value for a six-band curve, exposed so the `curves` plan case
   can record the raw mixed anchors, the value and the clamped value at each probe t.
   `raw_xy` and `default_xy` are as p448_atrous_scales takes them; `out` receives
   2 floats per sample (raw value, clamped value) and `mixed_xy` (may be null) the
   anchors after _apply_mix. */
__declspec(dllexport) int p448_curve(const float *raw_xy, const float *default_xy, int nbands,
                                     float mixv, const float *t, int nt, float *out, int nout,
                                     float *mixed_xy)
{
  if(!raw_xy || !t || !out || nbands < 2 || nbands > 6) return -1;
  if(nout < nt * 2) return -1;
  float x[6], y[6];
  for(int k = 0; k < nbands; k++)
  {
    const float px = raw_xy[2 * k];
    const float py = raw_xy[2 * k + 1];
    const float dx = default_xy ? default_xy[2 * k] : (float)k / 5.0f;
    const float dy = default_xy ? default_xy[2 * k + 1] : 0.5f;
    x[k] = fminf(1.0f, fmaxf(0.0f, px + (mixv - 1.0f) * (px - dx)));
    y[k] = fminf(1.0f, fmaxf(0.0f, py + (mixv - 1.0f) * (py - dy)));
    if(mixed_xy)
    {
      mixed_xy[2 * k + 0] = x[k];
      mixed_xy[2 * k + 1] = y[k];
    }
  }
  for(int i = 0; i < nt; i++)
  {
    out[2 * i + 0] = p448_curve_raw(x, y, nbands, t[i]);
    out[2 * i + 1] = p448_curve_value(x, y, nbands, t[i]);
  }
  return 0;
}
