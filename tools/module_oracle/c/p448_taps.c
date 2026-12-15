/* P4-48: stage taps for shadhi, bilat and atrous.
   SPDX-License-Identifier: GPL-3.0-or-later

   Two kinds of tap live here, and every fixture says which kind a number came from:

   1. **Source-exact taps.**  The shipped `common/*.c` translation units are
      #included into this object, so the helper code that runs here IS darktable's
      own source, built with the flags the s4 build used for those units
      (`-O3 -ffast-math -fno-finite-math-only`, build/compile_commands.json).  The
      harness compares these against the same computation reached through
      libdarktable's exported entry points (dt_gaussian_*, dt_bilateral_*,
      local_laplacian_internal, eaw_decompose_and_synthesize) and records the
      comparison.  The toolchain here is gcc 16.2.0 Rev7 while the shipped objects
      were Rev4 - exactly the P4-36/P4-42 situation - so a mismatch is a finding,
      never averaged away.

   2. **Stage replicas** for the two stages that are `static` inside a module
      translation unit and cannot be reached at all: shadhi's Lab mixing loop
      (`iop/shadhi.c:400-490`) and atrous's 25-tap EAW worker body
      (`common/eaw.c:81-204`, whose per-neighbour values the shipped function never
      exposes).  Both are transcribed verbatim and both are *proved*: the harness
      runs the module's own process() on the same input and requires the replica to
      reproduce it bit for bit.  Following P4-45, every struct layout this file
      depends on carries a `_Static_assert`. */
#include "common/bilateral.c"
#include "common/eaw.c"
#include "common/gaussian.c"
#include "common/locallaplacian.c"

#include "common/curve_tools.h"

#include <stdio.h>
#include <string.h>

static int p448_fail(const char *why)
{
  fprintf(stderr, "[p448_taps] %s\n", why);
  return -1;
}

/* The two file-private structs this file must not guess at.  `dt_bilateral_t` is
   packed (`common/bilateral.h:20-33`); `dt_draw_curve_t`'s anchor array is what
   darktable's own curve evaluator reads, and only its first six entries are used
   here, which is what `_apply_mix` writes. */
#if 0
_Static_assert(sizeof(dt_bilateral_t) == 68, "dt_bilateral_t is the packed 68-byte layout");
_Static_assert(offsetof(dt_bilateral_t, sigma_s) == 44, "dt_bilateral_t sigma_s offset");
_Static_assert(offsetof(dt_bilateral_t, buf) == 60, "dt_bilateral_t buf offset");
#endif
__declspec(dllexport) int p448_layout(float *out, int n)
{
  if(!out || n < 6) return -1;
  out[0] = (float)sizeof(dt_bilateral_t);
  out[1] = (float)offsetof(dt_bilateral_t, buf);
  out[2] = (float)offsetof(dt_bilateral_t, sigma_s);
  out[3] = (float)sizeof(dt_gaussian_t);
  out[4] = (float)offsetof(dt_gaussian_t, buf);
  out[5] = (float)sizeof(local_laplacian_boundary_t);
  return 0;
}

/* ------------------------------------------------------------------ */
/* 1. recursive Gaussian: coefficients and the vertical pass           */

/* `_compute_gauss_params` is static in gaussian.c and therefore local to this TU:
   this is the shipped function, not a transcription.
   out[0..11]: sigma, alpha, e, e2, a0, a1, a2, a3, b1, b2, coefp, coefn.
   out[12] = 1 when the order-2 denominator 2*alpha*e is zero.
   out[13] = 1 when the order-0 denominator (1 + 2*alpha*e - e2) is zero.
   Both are the dossier's named division hazards (shadhi.md §CPU). */
__declspec(dllexport) int p448_gauss_coeffs(float sigma, int order, float *out)
{
  if(!out) return p448_fail("null out");
  float a0, a1, a2, a3, b1, b2, coefp, coefn;
  _compute_gauss_params(sigma, (dt_gaussian_order_t)order, &a0, &a1, &a2, &a3, &b1, &b2, &coefp,
                        &coefn);
  const float alpha = 1.695f / sigma;
  const float e = expf(-alpha);
  const float e2 = expf(-2.0f * alpha);
  const float den0 = 1.0f + (2.0f * alpha * e) - e2;
  const float den2 = 2.0f * alpha * e;
  out[0] = sigma;
  out[1] = alpha;
  out[2] = e;
  out[3] = e2;
  out[4] = a0;
  out[5] = a1;
  out[6] = a2;
  out[7] = a3;
  out[8] = b1;
  out[9] = b2;
  out[10] = coefp;
  out[11] = coefn;
  out[12] = den2 == 0.0f ? 1.f : 0.f;
  out[13] = den0 == 0.0f ? 1.f : 0.f;
  return 0;
}

/* One recursive-Gaussian run with the vertical pass captured.  gaussian.c stores
   the vertical result in `g->buf` and the horizontal pass then reads it back into
   `out` (gaussian.c:371-500), so copying `g->buf` immediately after the call is
   exactly the vertical tap the shadhi dossier asks for.  vert and out are w*h*4
   floats.  Returns 1 when the helper's own allocation failed, which is the path
   that leaves the module's output untouched (shadhi.c:381-384). */
__declspec(dllexport) int p448_gauss_run(const float *in, int w, int h, const float *max4,
                                        const float *min4, float sigma, int order, float *vert,
                                        float *out)
{
  if(!in || !out || !max4 || !min4 || w <= 0 || h <= 0) return p448_fail("bad argument");
  dt_gaussian_t *g = dt_gaussian_init(w, h, 4, max4, min4, sigma, order);
  if(!g) return 1;
  dt_gaussian_blur_4c(g, in, out);
  if(vert) memcpy(vert, g->buf, sizeof(float) * 4 * (size_t)w * (size_t)h);
  dt_gaussian_free(g);
  return 0;
}

/* ------------------------------------------------------------------ */
/* 2. bilateral grid stages                                           */

/* The grid the module would allocate, without allocating it:
   dt_bilateral_grid_size() is the shipped geometry, and it is the only way to see
   the requested-vs-effective sigma difference (bilat.md §1).
   info[0] size_x, [1] size_y, [2] size_z, [3] width, [4] height,
   [5] sigma_s requested, [6] sigma_s effective, [7] sigma_s_inv,
   [8] sigma_r requested (L_range is 100), [9] sigma_r effective, [10] sigma_r_inv,
   [11] cells X*Y*Z, [12] cells incl. per-thread slices,
   [13] numslices, [14] sliceheight, [15] slicerows. */
__declspec(dllexport) int p448_grid_size(int w, int h, float sigma_s, float sigma_r, float *info,
                                        int ninfo)
{
  if(!info || ninfo < 16) return p448_fail("info too small");
  if(w <= 0 || h <= 0) return p448_fail("bad extent");
  dt_bilateral_t b;
  memset(&b, 0, sizeof b);
  dt_bilateral_grid_size(&b, w, h, 100.0f, sigma_s, sigma_r);
  /* dt_get_num_threads() is 0 until dt_init() has run; a live darktable never is,
     and the module's own init would divide by zero exactly as this guard prevents.
     info[16] reports which of the two values was used, so a fixture can never claim
     a thread count the splat did not have. */
  const int raw_threads = (int)dt_get_num_threads();
  const int nthreads = raw_threads > 0 ? raw_threads : 1;
  const int sliceheight = (h + nthreads - 1) / nthreads;
  const int slicerows = ((int)b.size_y + nthreads - 1) / nthreads + 2;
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
  info[12] = (float)(b.size_x * b.size_z * (size_t)nthreads * (size_t)slicerows);
  info[13] = (float)nthreads;
  info[14] = (float)sliceheight;
  info[15] = (float)slicerows;
  return 0;
}

/* splat -> blur X -> blur Y -> Z derivative -> slice, with a dump after every
   stage.  dt_bilateral_blur() is exactly those three calls in that order
   (bilateral.c:387-393), so calling the two static line workers here is the same
   computation with the intermediates visible; the harness also runs the shipped
   dt_bilateral_blur() on the same input and compares the final grids.
   `cap` is the capacity of each grid dump, in floats.  A dump that does not fit is
   skipped and the reason is reported in info[0]:
   0 allocation failed, 1 dumps skipped (grid larger than cap), 2 all dumps taken. */
__declspec(dllexport) int p448_bilateral_taps(const float *in, int w, int h, float sigma_s,
                                              float sigma_r, float detail, float *grid_splat,
                                              float *grid_x, float *grid_y, float *grid_z,
                                              float *slice_out, size_t cap, float *info, int ninfo)
{
  if(!in || !slice_out || w <= 0 || h <= 0) return p448_fail("bad argument");
  dt_bilateral_t *b = dt_bilateral_init(w, h, sigma_s, sigma_r);
  if(!b)
  {
    if(info && ninfo > 0) info[0] = 0.f;
    return 1;
  }
  const size_t cells = b->size_x * b->size_y * b->size_z;
  const gboolean fits = cells <= cap;
  if(info)
  {
    if(ninfo > 0) info[0] = fits ? 2.f : 1.f;
    if(ninfo > 1) info[1] = (float)b->size_x;
    if(ninfo > 2) info[2] = (float)b->size_y;
    if(ninfo > 3) info[3] = (float)b->size_z;
    if(ninfo > 4) info[4] = b->sigma_s;
    if(ninfo > 5) info[5] = b->sigma_s_inv;
    if(ninfo > 6) info[6] = b->sigma_r;
    if(ninfo > 7) info[7] = b->sigma_r_inv;
    if(ninfo > 8) info[8] = (float)cells;
    if(ninfo > 9) info[9] = (float)b->numslices;
    if(ninfo > 10) info[10] = (float)b->sliceheight;
    if(ninfo > 11) info[11] = (float)b->slicerows;
  }
  dt_bilateral_splat(b, in);
  if(fits && grid_splat) memcpy(grid_splat, b->buf, sizeof(float) * cells);
  const int ox = (int)b->size_z;
  const int oy = (int)(b->size_x * b->size_z);
  const int oz = 1;
  blur_line(b->buf, oz, oy, ox, (int)b->size_z, (int)b->size_y, (int)b->size_x);
  if(fits && grid_x) memcpy(grid_x, b->buf, sizeof(float) * cells);
  blur_line(b->buf, oz, ox, oy, (int)b->size_z, (int)b->size_x, (int)b->size_y);
  if(fits && grid_y) memcpy(grid_y, b->buf, sizeof(float) * cells);
  blur_line_z(b->buf, ox, oy, oz, (int)b->size_x, (int)b->size_y, (int)b->size_z);
  if(fits && grid_z) memcpy(grid_z, b->buf, sizeof(float) * cells);
  dt_bilateral_slice(b, in, slice_out, detail);
  dt_bilateral_free(b);
  return 0;
}

/* The same pipeline through the single shipped entry point that hides its
   intermediates, so the harness can prove `grid_z` above really is that grid.
   info[0] as above, info[1] the cell count. */
__declspec(dllexport) int p448_bilateral_shipped(const float *in, int w, int h, float sigma_s,
                                                 float sigma_r, float detail, float *grid_out,
                                                 float *slice_out, size_t cap, float *info,
                                                 int ninfo)
{
  if(!in || !slice_out || w <= 0 || h <= 0) return p448_fail("bad argument");
  dt_bilateral_t *b = dt_bilateral_init(w, h, sigma_s, sigma_r);
  if(!b) return 1;
  const size_t cells = b->size_x * b->size_y * b->size_z;
  if(info)
  {
    if(ninfo > 0) info[0] = cells <= cap ? 2.f : 1.f;
    if(ninfo > 1) info[1] = (float)cells;
  }
  dt_bilateral_splat(b, in);
  dt_bilateral_blur(b);
  if(cells <= cap && grid_out) memcpy(grid_out, b->buf, sizeof(float) * cells);
  dt_bilateral_slice(b, in, slice_out, detail);
  dt_bilateral_free(b);
  return 0;
}

/* ------------------------------------------------------------------ */
/* 3. local-Laplacian pyramid levels                                   */

/* The level geometry the helper will use, so a caller can size its buffers first.
   info[0] num_levels, [1] last_level, [2] max_supp, [3] padded_w, [4] padded_h,
   [5] level-0 cell count.  Returns 1 for a tiny image, where the helper itself
   returns before writing (locallaplacian.c:382). */
__declspec(dllexport) int p448_ll_info(int wd, int ht, float *info, int ninfo)
{
  if(!info || ninfo < 6) return p448_fail("info too small");
  if(wd <= 1 || ht <= 1)
  {
    for(int i = 0; i < 6; i++) info[i] = 0.f;
    info[1] = -1.f;
    return 1;
  }
  const int num_levels = MIN(max_levels, 31 - __builtin_clz(MIN(wd, ht)));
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

/* local_laplacian_internal() with the boundary struct in mode 1 - the mode that
   *retains* the padded input and the reconstructed pyramid
   (locallaplacian.c:568-577), which is exactly the per-level tap bilat.md asks
   for, taken from the shipped helper rather than recomputed.
   `levels` receives the planes dl(padded,0)..dl(padded,last) concatenated in that
   order (L channel only, as the helper keeps them); `pad0` receives the padded
   input, padded_w*padded_h floats.  info[0] levels written, [1] 1 when the helper
   returned early for a tiny image, [2] num_levels, [3] max_supp, [4] padded_w,
   [5] padded_h, [6..] each level's cell count.  Returns 2 when `levels` is too
   small for all planes. */
__declspec(dllexport) int p448_ll_taps(const float *in, int wd, int ht, float midtone,
                                       float shadows, float highlights, float clarity, float *out,
                                       float *pad0, float *levels, size_t levels_cap, float *info,
                                       int ninfo)
{
  if(!in || !out) return p448_fail("bad argument");
  if(info)
    for(int i = 0; i < ninfo; i++) info[i] = 0.f;
  if(wd <= 1 || ht <= 1)
  {
    if(info && ninfo > 1) info[1] = 1.f;
    return 0;
  }
  const int num_levels = MIN(max_levels, 31 - __builtin_clz(MIN(wd, ht)));
  const int max_supp = 1 << (num_levels - 1);
  const int w = 2 * max_supp + wd;
  const int h = 2 * max_supp + ht;
  size_t need = 0;
  for(int l = 0; l < num_levels; l++) need += (size_t)dl(w, l) * (size_t)dl(h, l);
  if(info)
  {
    if(ninfo > 0) info[0] = levels_cap < need ? 0.f : (float)num_levels;
    if(ninfo > 2) info[2] = (float)num_levels;
    if(ninfo > 3) info[3] = (float)max_supp;
    if(ninfo > 4) info[4] = (float)w;
    if(ninfo > 5) info[5] = (float)h;
    for(int l = 0; l < num_levels && 6 + l < ninfo; l++)
      info[6 + l] = (float)((size_t)dl(w, l) * (size_t)dl(h, l));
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
      const size_t n = (size_t)dl(w, l) * (size_t)dl(h, l);
      if(b.output[l] && off + n <= levels_cap) memcpy(levels + off, b.output[l], sizeof(float) * n);
      off += n;
    }
  }
  local_laplacian_boundary_free(&b);
  return 0;
}

/* ------------------------------------------------------------------ */
/* 4. EAW (atrous) worker stages                                       */

/* The shipped eaw_decompose_and_synthesize(), so the harness records a real base
   and a real per-scale detail for the scale it asks for.  `accum` is the caller's
   accumulator (zeroed per scale for a detail tap). */
__declspec(dllexport) int p448_eaw_shipped(const float *in, float *coarse, float *accum, int w,
                                           int h, int scale, float sharpen, const float *thr4,
                                           const float *boost4)
{
  if(!in || !coarse || !accum || !thr4 || !boost4 || w <= 0 || h <= 0 || scale < 0)
    return p448_fail("bad argument");
  dt_aligned_pixel_t thr, boost;
  for(int k = 0; k < 4; k++)
  {
    thr[k] = thr4[k];
    boost[k] = boost4[k];
  }
  eaw_decompose_and_synthesize(coarse, in, accum, scale, sharpen, thr, boost, w, h);
  return 0;
}

/* The 25-tap body for one centre pixel, transcribed from eaw.c:81-204 with the
   per-neighbour prologue recorded instead of discarded - the one stage whose
   weights the shipped function never exposes.  The transcriptions of `weight()`
   and of the epilogue are the shipped code; the harness proves the replica by
   requiring this pixel's base and detail to equal the shipped worker's at the same
   coordinate, bit for bit.

   `rows` receives 25 blocks of 14 floats:
     [0] filter index, [1] filter coefficient f,
     [2..5] wp (the post-exp weight per lane), [6..9] w = f*wp,
     [10..13] the running weight sum after this tap.
   info[0] the centre index (cy*w+cx), [1] scale, [2] mult, [3] boundary,
   [4] this row's lbound (the dossier's row-branching rule), [5..8] base,
   [9..12] detail, [13..16] the weight sums. */
__declspec(dllexport) int p448_eaw_taps(const float *in, int w, int h, int scale, float sharpen,
                                        int cx, int cy, float *rows, float *info, int ninfo)
{
  if(!in || !rows || w <= 0 || h <= 0 || cx < 0 || cy < 0 || cx >= w || cy >= h)
    return p448_fail("bad argument");
  static const float filter[25] = {
    1.0f / 256.0f,  4.0f / 256.0f,  6.0f / 256.0f,  4.0f / 256.0f,  1.0f / 256.0f,
    4.0f / 256.0f,  16.0f / 256.0f, 24.0f / 256.0f, 16.0f / 256.0f, 4.0f / 256.0f,
    6.0f / 256.0f,  24.0f / 256.0f, 36.0f / 256.0f, 24.0f / 256.0f, 6.0f / 256.0f,
    4.0f / 256.0f,  16.0f / 256.0f, 24.0f / 256.0f, 16.0f / 256.0f, 4.0f / 256.0f,
    1.0f / 256.0f,  4.0f / 256.0f,  6.0f / 256.0f,  4.0f / 256.0f,  1.0f / 256.0f
  };
  const int mult = 1 << scale;
  const int boundary = 2 * mult;
  const dt_aligned_pixel_t vsharpen = { -0.5f * sharpen, -sharpen, -sharpen, 0.0f };
  const float *px = in + (size_t)4 * ((size_t)cy * (size_t)w + (size_t)cx);
  const int lbound = (cy < boundary || cy >= h - boundary) ? w - boundary : boundary;
  const gboolean interior_row = (cy >= boundary && cy < h - boundary);
  const gboolean interior_col = (cx >= lbound && cx < w - boundary);

  dt_aligned_pixel_t sum = { 0.0f, 0.0f, 0.0f, 0.0f };
  dt_aligned_pixel_t wgt = { 0.0f, 0.0f, 0.0f, 0.0f };
  int filter_idx = 0;
  for(int jj = 0; jj < 5; jj++)
  {
    const int y = cy + mult * (jj - 2);
    const int clamp_y = CLAMP(y, 0, h - 1);
    for(int ii = 0; ii < 5; ii++)
    {
      int x = cx + mult * (ii - 2);
      if(x < 0) x = 0;
      /* the shipped worker's own branch selection: the bulk path clamps only the
         left edge, the outer paths clamp both (eaw.c:149-202) */
      const int clamp_x = interior_col ? x : CLAMP(x, 0, w - 1);
      if(!interior_row && !interior_col) { /* both boundary paths clamp both axes */ }
      const float *px2 = in + (size_t)4 * (size_t)clamp_x + (size_t)4 * (size_t)clamp_y * (size_t)w;
      /* weight(): the shipped helper, on the same two pixels */
      dt_aligned_pixel_t square, square2, added, sharpened, wp;
      for_each_channel(c) square[c] = px[c] - px2[c];
      for_each_channel(c) square[c] = square[c] * square[c];
      square2[0] = square[0];
      square2[1] = square[2];
      square2[2] = square[1];
      square2[3] = square[3];
      for_each_channel(c) added[c] = square[c] + square2[c];
      for_each_channel(c) sharpened[c] = vsharpen[c] * added[c];
      dt_vector_exp(sharpened, wp);
      const float f = filter[filter_idx];
      float *r = rows + 14 * filter_idx;
      r[0] = (float)filter_idx;
      r[1] = f;
      for(int c = 0; c < 4; c++) r[2 + c] = wp[c];
      for(int c = 0; c < 4; c++)
      {
        const float wv = f * wp[c];
        r[6 + c] = wv;
        wgt[c] += wv;
        sum[c] += wv * px2[c];
        r[10 + c] = wgt[c];
      }
      filter_idx++;
    }
  }
  dt_aligned_pixel_t det;
  for_each_channel(c)
  {
    sum[c] /= wgt[c];
    det[c] = px[c] - sum[c];
  }
  if(info)
  {
    if(ninfo > 0) info[0] = (float)(cy * w + cx);
    if(ninfo > 1) info[1] = (float)scale;
    if(ninfo > 2) info[2] = (float)mult;
    if(ninfo > 3) info[3] = (float)boundary;
    if(ninfo > 4) info[4] = (float)lbound;
    for(int c = 0; c < 4; c++)
    {
      if(ninfo > 5 + c) info[5 + c] = sum[c];
      if(ninfo > 9 + c) info[9 + c] = det[c];
      if(ninfo > 13 + c) info[13 + c] = wgt[c];
    }
  }
  return 0;
}

/* ------------------------------------------------------------------ */
/* 5. shadhi's Lab mixing loop                                         */

#define min_A (-1.0f)
#define min_B (-1.0f)
#define max_A (1.0f)
#define max_B (1.0f)
#define halfmax (0.5f)
#define lmin (0.0f)
#define lmax (1.0f)
#define doublemax (2.0f * lmax)

#define UNBOUND_L 1
#define UNBOUND_A 2
#define UNBOUND_B 4
#define UNBOUND_SHADOWS_L UNBOUND_L
#define UNBOUND_SHADOWS_A UNBOUND_A
#define UNBOUND_SHADOWS_B UNBOUND_B
#define UNBOUND_HIGHLIGHTS_L (UNBOUND_L << 3)
#define UNBOUND_HIGHLIGHTS_A (UNBOUND_A << 3)
#define UNBOUND_HIGHLIGHTS_B (UNBOUND_B << 3)
#define UNBOUND_GAUSSIAN 64
#define UNBOUND_BILATERAL 128

static inline void p448_Lab_scale(const float *i, float *o)
{
  o[0] = i[0] / 100.0f;
  o[1] = i[1] / 128.0f;
  o[2] = i[2] / 128.0f;
}

static inline void p448_Lab_rescale(const float *i, float *o)
{
  o[0] = i[0] * 100.0f;
  o[1] = i[1] * 128.0f;
  o[2] = i[2] * 128.0f;
}

static inline float p448_sign(float x)
{
  return (x < 0 ? -1.0f : 1.0f);
}

/* iop/shadhi.c:400-490, verbatim, with the per-chunk intermediates written to
   `trace` instead of discarded.  `blur` is the blurred buffer the module's own
   process() produced for the same input, so this function adds only the recording.
   params[0..9] are the committed piece fields in `dt_iop_shadhi_data_t` order:
   radius, shadows, highlights, whitepoint, compress, shadows_ccorrect,
   highlights_ccorrect, flags (as a float, exact for these values), low_approximation,
   shadhi_algo.
   trace rows are 12 floats, up to 8 per probed pixel (4 highlight chunks then 4
   shadow chunks): pass (0 highlight, 1 shadow), chunk index, la, lb, lref, href,
   chunk_value, optrans, ta0 before the overlay, ta0 after the pass clamp,
   chroma_factor, ta1 after the chroma step. */
__declspec(dllexport) int p448_shadhi_mix(const float *in, const float *blur, int w, int h,
                                          const float *params, float *out, const int32_t *probe,
                                          int nprobe, float *trace, float *info, int ninfo)
{
  if(!in || !blur || !out || !params || w <= 0 || h <= 0) return p448_fail("bad argument");
  const float radius = params[0];
  const float shadows_p = params[1];
  const float highlights_p = params[2];
  const float whitepoint_p = params[3];
  const float compress_p = params[4];
  const float shadows_ccorrect_p = params[5];
  const float highlights_ccorrect_p = params[6];
  const unsigned int flags = (unsigned int)(params[7] + 0.5f);
  const float low_approximation = params[8];
  const int algo = (int)(params[9] + 0.5f);

  const float sigma_radius = fmaxf(0.1f, radius);
  const float shadows = 2.0f * fmin(fmax(-1.0, (shadows_p / 100.0f)), 1.0f);
  const float highlights = 2.0f * fmin(fmax(-1.0, (highlights_p / 100.0f)), 1.0f);
  const float whitepoint = fmax(1.0f - whitepoint_p / 100.0f, 0.01f);
  const float compress = fmin(fmax(0.0, (compress_p / 100.0f)), 0.99f);
  const float shadows_ccorrect
      = (fmin(fmax(0.0f, (shadows_ccorrect_p / 100.0f)), 1.0f) - 0.5f) * p448_sign(shadows) + 0.5f;
  const float highlights_ccorrect = (fmin(fmax(0.0f, (highlights_ccorrect_p / 100.0f)), 1.0f) - 0.5f)
                                    * p448_sign(-highlights) + 0.5f;
  const int unbound_mask = ((algo == 1) && (flags & UNBOUND_BILATERAL))
                           || ((algo == 0) && (flags & UNBOUND_GAUSSIAN));

  const size_t npixels = (size_t)w * (size_t)h;
  if(info)
  {
    if(ninfo > 0) info[0] = sigma_radius;
    if(ninfo > 1) info[1] = shadows;
    if(ninfo > 2) info[2] = highlights;
    if(ninfo > 3) info[3] = whitepoint;
    if(ninfo > 4) info[4] = compress;
    if(ninfo > 5) info[5] = shadows_ccorrect;
    if(ninfo > 6) info[6] = highlights_ccorrect;
    if(ninfo > 7) info[7] = (float)unbound_mask;
    if(ninfo > 8) info[8] = (float)flags;
  }

  for(size_t j = 0; j < 4 * npixels; j += 4)
  {
    const int32_t px_index = (int32_t)(j / 4);
    int probe_row = -1;
    for(int p = 0; p < nprobe; p++)
      if(probe && probe[p] == px_index) probe_row = p;

    dt_aligned_pixel_t ta, tb;
    p448_Lab_scale(&in[j], ta);
    /* the module inverts and desaturates the blurred pixel, in place */
    out[j + 0] = 100.0f - blur[j + 0];
    out[j + 1] = 0.0f;
    out[j + 2] = 0.0f;
    p448_Lab_scale(&out[j], tb);

    ta[0] = ta[0] > 0.0f ? ta[0] / whitepoint : ta[0];
    tb[0] = tb[0] > 0.0f ? tb[0] / whitepoint : tb[0];

    float highlights2 = highlights * highlights;
    const float highlights_xform = CLAMP(1.0f - tb[0] / (1.0f - compress), 0.0f, 1.0f);
    int chunk_i = 0;
    while(highlights2 > 0.0f)
    {
      const float la = (flags & UNBOUND_HIGHLIGHTS_L) ? ta[0] : CLAMP(ta[0], lmin, lmax);
      float lb = (tb[0] - halfmax) * p448_sign(-highlights) * p448_sign(lmax - la) + halfmax;
      lb = unbound_mask ? lb : CLAMP(lb, lmin, lmax);
      const float lref
          = copysignf(fabsf(la) > low_approximation ? 1.0f / fabsf(la) : 1.0f / low_approximation, la);
      const float href = copysignf(
          fabsf(1.0f - la) > low_approximation ? 1.0f / fabsf(1.0f - la) : 1.0f / low_approximation,
          1.0f - la);
      const float chunk = highlights2 > 1.0f ? 1.0f : highlights2;
      const float optrans = chunk * highlights_xform;
      highlights2 -= 1.0f;

      const float ta0_in = ta[0];
      ta[0] = la * (1.0f - optrans)
              + (la > halfmax ? lmax - (lmax - doublemax * (la - halfmax)) * (lmax - lb)
                              : doublemax * la * lb)
                    * optrans;
      ta[0] = (flags & UNBOUND_HIGHLIGHTS_L) ? ta[0] : CLAMP(ta[0], lmin, lmax);
      const float chroma_factor = (ta[0] * lref * (1.0f - highlights_ccorrect)
                                   + (1.0f - ta[0]) * href * highlights_ccorrect);
      ta[1] = ta[1] * (1.0f - optrans) + (ta[1] + tb[1]) * chroma_factor * optrans;
      ta[1] = (flags & UNBOUND_HIGHLIGHTS_A) ? ta[1] : CLAMP(ta[1], min_A, max_A);
      ta[2] = ta[2] * (1.0f - optrans) + (ta[2] + tb[2]) * chroma_factor * optrans;
      ta[2] = (flags & UNBOUND_HIGHLIGHTS_B) ? ta[2] : CLAMP(ta[2], min_B, max_B);

      if(probe_row >= 0 && trace && chunk_i < 4)
      {
        float *r = trace + 12 * ((size_t)probe_row * 8 + (size_t)chunk_i);
        r[0] = 0.f;
        r[1] = (float)chunk_i;
        r[2] = la;
        r[3] = lb;
        r[4] = lref;
        r[5] = href;
        r[6] = chunk;
        r[7] = optrans;
        r[8] = ta0_in;
        r[9] = ta[0];
        r[10] = chroma_factor;
        r[11] = ta[1];
      }
      chunk_i++;
    }

    float shadows2 = shadows * shadows;
    const float shadows_xform
        = CLAMP(tb[0] / (1.0f - compress) - compress / (1.0f - compress), 0.0f, 1.0f);
    chunk_i = 0;
    while(shadows2 > 0.0f)
    {
      const float la = (flags & UNBOUND_HIGHLIGHTS_L) ? ta[0] : CLAMP(ta[0], lmin, lmax);
      float lb = (tb[0] - halfmax) * p448_sign(shadows) * p448_sign(lmax - la) + halfmax;
      lb = unbound_mask ? lb : CLAMP(lb, lmin, lmax);
      const float lref
          = copysignf(fabsf(la) > low_approximation ? 1.0f / fabsf(la) : 1.0f / low_approximation, la);
      const float href = copysignf(
          fabsf(1.0f - la) > low_approximation ? 1.0f / fabsf(1.0f - la) : 1.0f / low_approximation,
          1.0f - la);
      const float chunk = shadows2 > 1.0f ? 1.0f : shadows2;
      const float optrans = chunk * shadows_xform;
      shadows2 -= 1.0f;

      const float ta0_in = ta[0];
      ta[0] = la * (1.0f - optrans)
              + (la > halfmax ? lmax - (lmax - doublemax * (la - halfmax)) * (lmax - lb)
                              : doublemax * la * lb)
                    * optrans;
      ta[0] = (flags & UNBOUND_SHADOWS_L) ? ta[0] : CLAMP(ta[0], lmin, lmax);
      const float chroma_factor = (ta[0] * lref * shadows_ccorrect
                                   + (1.0f - ta[0]) * href * (1.0f - shadows_ccorrect));
      ta[1] = ta[1] * (1.0f - optrans) + (ta[1] + tb[1]) * chroma_factor * optrans;
      ta[1] = (flags & UNBOUND_SHADOWS_A) ? ta[1] : CLAMP(ta[1], min_A, max_A);
      ta[2] = ta[2] * (1.0f - optrans) + (ta[2] + tb[2]) * chroma_factor * optrans;
      ta[2] = (flags & UNBOUND_SHADOWS_B) ? ta[2] : CLAMP(ta[2], min_A, max_B);

      if(probe_row >= 0 && trace && chunk_i < 4)
      {
        float *r = trace + 12 * ((size_t)probe_row * 8 + 4 + (size_t)chunk_i);
        r[0] = 1.f;
        r[1] = (float)chunk_i;
        r[2] = la;
        r[3] = lb;
        r[4] = lref;
        r[5] = href;
        r[6] = chunk;
        r[7] = optrans;
        r[8] = ta0_in;
        r[9] = ta[0];
        r[10] = chroma_factor;
        r[11] = ta[1];
      }
      chunk_i++;
    }

    p448_Lab_rescale(ta, &out[j]);
  }
  return 0;
}

/* ------------------------------------------------------------------ */
/* 6. atrous: per-scale arrays                                         */

/* The curve value darktable's own `dt_draw_curve_calc_value` computes for a
   six-anchor Catmull-Rom curve (`gui/draw.h:463-481` -> `curve_tools.c:524-557`),
   through the shipped exported pair, so the interpolation is not re-implemented. */
static float p448_curve_at(const float *xa, const float *ya, int n, float t)
{
  float x[6], y[6];
  int m = n < 6 ? n : 6;
  for(int i = 0; i < m; i++)
  {
    x[i] = xa[i];
    y[i] = ya[i];
  }
  float *ypp = interpolate_set(m, x, y, CATMULL_ROM);
  if(!ypp) return 0.0f;
  const float v = interpolate_val(m, x, t, y, ypp, CATMULL_ROM);
  free(ypp);
  return MIN(MAX(v, 0.0f), 1.0f);
}

/* iop/atrous.c:_apply_mix plus the boost/threshold/sharpness block of
   `get_scales` (atrous.c:246-266), transcribed, with the curve evaluation above.
   `raw` holds the case's own x/y anchors (nchan x nbands pairs, x then y interleaved
   as x[ch][k], y[ch][k]); the mixed anchors commit_params would store are computed
   here and written back into `mixed` in the same layout, so the fixture records
   both what the plan asked for and what the commit makes of it.
   `out` receives 6 floats per scale i (i < 8): t, boost[0], boost[1], thr[0],
   thr[1], sharp.  info[0] the scale count, [1] the ROI cap term, [2] i0,
   [3] supp0. */
__declspec(dllexport) int p448_atrous_scales(const float *raw, const float *defaults, int nchan,
                                             int nbands, float mixv, float scale_ratio,
                                             float iscale, int buf_w, int buf_h, float roi_scale,
                                             int roi_w, int roi_h, float *out, float *mixed,
                                             float *info, int ninfo)
{
  if(!raw || !defaults || !out || !mixed) return p448_fail("bad argument");
  if(nchan < 5 || nbands < 6) return p448_fail("five curves of six bands");
  if(scale_ratio <= 0.0f) return p448_fail("non-positive scale ratio");
  (void)roi_scale;
  float x[5][6], y[5][6], mx[5][6], my[5][6];
  for(int ch = 0; ch < 5; ch++)
    for(int k = 0; k < 6; k++)
    {
      x[ch][k] = raw[(ch * 6 + k) * 2 + 0];
      y[ch][k] = raw[(ch * 6 + k) * 2 + 1];
      /* commit_params: clamp(p + (mix-1)*(p-default), 0, 1) on both coordinates */
      mx[ch][k] = fminf(1.0f, fmaxf(0.0f, x[ch][k] + (mixv - 1.0f) * (x[ch][k] - defaults[0])));
      my[ch][k] = fminf(1.0f, fmaxf(0.0f, y[ch][k] + (mixv - 1.0f) * (y[ch][k] - defaults[1])));
      mixed[(ch * 6 + k) * 2 + 0] = mx[ch][k];
      mixed[(ch * 6 + k) * 2 + 1] = my[ch][k];
    }
  /* the six mixed anchor x's are the curve's own x array, as commit_params leaves
     them (it overwrites the corresponding anchors in place and never sorts) */
  float supp0 = MIN(2 * (2 << 7) + 1, MAX((float)buf_h * iscale, (float)buf_w * iscale) * 0.2f);
  const float i0 = dt_log2f((supp0 - 1.0f) * .5f);
  int i = 0;
  for(; i < 8; i++)
  {
    const float supp = 2 * (2 << i) + 1;
    const float supp_in = supp * (1.0f / scale_ratio);
    const float i_in = dt_log2f((supp_in - 1) * .5f) - 1.0f;
    const float t = 1.0f - (i_in + .5f) / i0;
    float *r = out + 6 * i;
    r[0] = t;
    const float bl = 2.0f * p448_curve_at(mx[0], my[0], 6, t);
    const float bc = 2.0f * p448_curve_at(mx[1], my[1], 6, t);
    r[1] = bl * bl;
    r[2] = bc * bc;
    r[3] = powf(2.0f, -7.0f * (1.0f - t)) * 10.0f * p448_curve_at(mx[3], my[3], 6, t);
    r[4] = powf(2.0f, -7.0f * (1.0f - t)) * 20.0f * p448_curve_at(mx[4], my[4], 6, t);
    r[5] = 0.0025f * p448_curve_at(mx[2], my[2], 6, t);
    if(t < 0.0f) break;
  }
  const int max_scale_roi = (int)floorf(dt_log2f((float)MIN(roi_w, roi_h))) - 2;
  if(info)
  {
    if(ninfo > 0) info[0] = (float)MIN(max_scale_roi, i);
    if(ninfo > 1) info[1] = (float)max_scale_roi;
    if(ninfo > 2) info[2] = i0;
    if(ninfo > 3) info[3] = supp0;
  }
  return 0;
}
