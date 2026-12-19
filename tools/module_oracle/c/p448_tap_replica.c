/* P4-48 tap, stage replicas: the three stages darktable does not expose.
   SPDX-License-Identifier: GPL-3.0-or-later

   Each function here is a transcription of the shipped source, line for line, and
   each is PROVED before a fixture uses it - so the fixture never rests on a
   re-derivation that was not validated:

     1. the bilateral line passes (blur_line / blur_line_z, common/bilateral.c:293-378):
        p448_bilateral_stages() is required to reproduce the grid the shipped
        dt_bilateral_blur() leaves, lane for lane (bin/p448_xcheck.exe);
     2. the EAW 25-tap body (common/eaw.c:81-204): p448_eaw_taps() is required to
        reproduce the shipped worker's base and detail at the same pixel;
     3. shadhi's Lab mixing loop (iop/shadhi.c:400-490): p448_shadhi_mix() is required
        to reproduce the module's own process() output, given that process()'s blur.

   A transcription that drifts from its source cannot pass those checks, so the
   harness reports the divergence instead of a fixture.  The one known limit is
   code generation: this toolchain is gcc 16.2.0 Rev7, the shipped objects Rev4. Where
   the two disagree, the shipped object (reached through p448_tap_shipped.c) is what
   the fixture uses and the replica is reported as a cross-check, not as the oracle. */
#include "common/bilateral.h"
#include "common/darktable.h"
#include "common/math.h"

#include <math.h>
#include <stdint.h>
#include <string.h>

/* The grid is `packed` with a 64-byte-aligned buffer member, so the pointer sits at
   offset 64; the tap reads and writes that buffer in place, so the offset is pinned
   here as well as in p448_tap_shipped.c. */
_Static_assert(offsetof(dt_bilateral_t, buf) == 64, "dt_bilateral_t buf offset");
_Static_assert(offsetof(dt_bilateral_t, size_z) == 16, "dt_bilateral_t size_z offset");
_Static_assert(offsetof(dt_bilateral_t, numslices) == 32, "dt_bilateral_t numslices offset");

/* ---- 1. bilateral line passes ------------------------------------------ */

/* The bilateral line passes share bilateral.c's own file-scope pragma
   (common/bilateral.c:19-25): that pragma is what makes the shipped object contract
   its multiplies into FMAs, and a replica compiled without it is a different
   function. The pragma is scoped to the two functions below by push/pop. */
#pragma GCC push_options
#pragma GCC optimize("finite-math-only", "fp-contract=fast", "fast-math", "no-math-errno")

/* common/bilateral.c:334-378, verbatim: the X/Y pass. */
static void p448_blur_line(float *buf, const int offset1, const int offset2, const int offset3,
                           const int size1, const int size2, const int size3)
{
  const float w0 = 6.f / 16.f;
  const float w1 = 4.f / 16.f;
  const float w2 = 1.f / 16.f;
  for(int k = 0; k < size1; k++)
  {
    size_t index = (size_t)k * offset1;
    for(int j = 0; j < size2; j++)
    {
      float tmp1 = buf[index];
      buf[index] = buf[index] * w0 + w1 * buf[index + offset3] + w2 * buf[index + 2 * offset3];
      index += offset3;
      float tmp2 = buf[index];
      buf[index] = buf[index] * w0 + w1 * (buf[index + offset3] + tmp1)
                   + w2 * buf[index + 2 * offset3];
      index += offset3;
      for(int i = 2; i < size3 - 2; i++)
      {
        const float tmp3 = buf[index];
        buf[index] = buf[index] * w0 + w1 * (buf[index + offset3] + tmp2)
                     + w2 * (buf[index + 2 * offset3] + tmp1);
        index += offset3;
        tmp1 = tmp2;
        tmp2 = tmp3;
      }
      const float tmp3 = buf[index];
      buf[index] = buf[index] * w0 + w1 * (buf[index + offset3] + tmp2) + w2 * tmp1;
      index += offset3;
      buf[index] = buf[index] * w0 + w1 * tmp3 + w2 * tmp2;
      index += offset3;
      index += offset2 - offset3 * size3;
    }
  }
}

/* common/bilateral.c:293-331, verbatim: the Z derivative pass. */
static void p448_blur_line_z(float *buf, const int offset1, const int offset2, const int offset3,
                             const int size1, const int size2, const int size3)
{
  const float w1 = 4.f / 16.f;
  const float w2 = 2.f / 16.f;
  for(int k = 0; k < size1; k++)
  {
    size_t index = (size_t)k * offset1;
    for(int j = 0; j < size2; j++)
    {
      float tmp1 = buf[index];
      buf[index] = w1 * buf[index + offset3] + w2 * buf[index + 2 * offset3];
      index += offset3;
      float tmp2 = buf[index];
      buf[index] = w1 * (buf[index + offset3] - tmp1) + w2 * buf[index + 2 * offset3];
      index += offset3;
      for(int i = 2; i < size3 - 2; i++)
      {
        const float tmp3 = buf[index];
        buf[index] = +w1 * (buf[index + offset3] - tmp2) + w2 * (buf[index + 2 * offset3] - tmp1);
        index += offset3;
        tmp1 = tmp2;
        tmp2 = tmp3;
      }
      const float tmp3 = buf[index];
      buf[index] = w1 * (buf[index + offset3] - tmp2) - w2 * tmp1;
      index += offset3;
      buf[index] = -w1 * tmp3 - w2 * tmp2;
      index += offset3;
      index += offset2 - offset3 * size3;
    }
  }
}

#pragma GCC pop_options

/* splat -> X -> Y -> Z, dumping the merged grid after each stage.  The three passes
   and their order are dt_bilateral_blur's (bilateral.c:387-393); the grid and the
   splat are the shipped helpers, so every value before the first pass is the
   shipped one.
   `cap` is each dump's capacity in floats; info[0] 2 all dumps taken, 1 dumps
   skipped, 0 allocation failed, -2 no thread count. */
__declspec(dllexport) int p448_bilateral_stages(const float *in, int w, int h, float sigma_s,
                                                float sigma_r, float *grid_splat, float *grid_x,
                                                float *grid_y, float *grid_z, size_t cap, float *info,
                                                int ninfo)
{
  if(!in || w <= 0 || h <= 0) return -1;
  if((int)dt_get_num_threads() <= 0) return -2;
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
    if(ninfo > 4) info[4] = (float)cells;
    if(ninfo > 5) info[5] = b->sigma_s;
    if(ninfo > 6) info[6] = b->sigma_r;
    if(ninfo > 7) info[7] = (float)b->numslices;
    if(ninfo > 8) info[8] = (float)b->sliceheight;
    if(ninfo > 9) info[9] = (float)b->slicerows;
  }
  dt_bilateral_splat(b, in);
  if(fits && grid_splat) memcpy(grid_splat, b->buf, sizeof(float) * cells);
  const int ox = (int)b->size_z;
  const int oy = (int)(b->size_x * b->size_z);
  const int oz = 1;
  p448_blur_line(b->buf, oz, oy, ox, (int)b->size_z, (int)b->size_y, (int)b->size_x);
  if(fits && grid_x) memcpy(grid_x, b->buf, sizeof(float) * cells);
  p448_blur_line(b->buf, oz, ox, oy, (int)b->size_z, (int)b->size_x, (int)b->size_y);
  if(fits && grid_y) memcpy(grid_y, b->buf, sizeof(float) * cells);
  p448_blur_line_z(b->buf, ox, oy, oz, (int)b->size_x, (int)b->size_y, (int)b->size_z);
  if(fits && grid_z) memcpy(grid_z, b->buf, sizeof(float) * cells);
  dt_bilateral_free(b);
  return 0;
}

/* ---- 2. the EAW 25-tap body ------------------------------------------- */

/* The shipped `eaw.c.obj` has one scalar worker function and no vector clone
   symbols, so the 25-tap body it runs is not vectorised. With this toolchain's
   vectoriser the transcription below differed from the shipped worker by 1-2 ULP on
   about a third of the lanes; with the vectoriser off for these two functions only,
   the two are bit-identical for every scale (bin/p448_xcheck.exe). The attribute form
   is used rather than a file pragma so the rest of this file keeps the shipped units'
   flags: a pragma would reset them, which is exactly the trap that made a combined TU
   disagree earlier in this task. */

/* `weight()` from common/eaw.c:24-47, verbatim (the shipped helper is static). */
static inline void p448_eaw_weight(const dt_aligned_pixel_t c1, const dt_aligned_pixel_t c2,
                                   const dt_aligned_pixel_t sharpen, dt_aligned_pixel_t w)
{
  dt_aligned_pixel_t square;
  for_each_channel(c) square[c] = c1[c] - c2[c];
  for_each_channel(c) square[c] = square[c] * square[c];
  const dt_aligned_pixel_t square2 = { square[0], square[2], square[1], square[3] };
  dt_aligned_pixel_t added;
  for_each_channel(c)
    added[c] = square[c] + square2[c];
  dt_aligned_pixel_t sharpened;
  for_each_channel(c)
    sharpened[c] = sharpen[c] * added[c];
  dt_vector_exp(sharpened, w);
}

/* The 25-tap body for one centre pixel: common/eaw.c:134-204 with the per-tap
   prologue recorded instead of discarded.
   `rows` receives 25 blocks of 14 floats:
     [0] tap index, [1] filter coefficient f,
     [2..5] wp (the post-exp weight per lane), [6..9] w = f*wp,
     [10..13] the running weight sum after this tap.
   info[0] centre index, [1] scale, [2] mult, [3] boundary, [4] this row's lbound,
   [5..8] base (the weighted mean), [9..12] the raw detail (centre - base),
   [13..16] the weight sums, [17] 1 when the shipped worker's branch for this pixel
   clamps both axes (the first/last `boundary` rows) and 0 when it uses the interior
   path. */
__declspec(dllexport) __attribute__((optimize("no-tree-vectorize")))
int p448_eaw_taps(const float *in, int w, int h, int scale, float sharpen,
                                        int cx, int cy, float *rows, float *info, int ninfo)
{
  if(!in || !rows || w <= 0 || h <= 0 || cx < 0 || cy < 0 || cx >= w || cy >= h) return -1;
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
  /* the shipped worker's three row cases (eaw.c:145-202): the first and last
     `boundary` rows clamp both axes for the whole row; an interior row clamps only
     its first and last `boundary` columns, and the bulk path clamps the left edge
     alone */
  const int lbound = (cy < boundary || cy >= h - boundary) ? w - boundary : boundary;
  const gboolean bulk = (cx >= lbound && cx < w - boundary);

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
      const int clamp_x = bulk ? x : CLAMP(x, 0, w - 1);
      const float *px2 = in + (size_t)4 * (size_t)clamp_x + (size_t)4 * (size_t)clamp_y * (size_t)w;
      dt_aligned_pixel_t a, b, wp;
      memcpy(a, px, sizeof(float) * 4);
      memcpy(b, px2, sizeof(float) * 4);
      p448_eaw_weight(a, b, vsharpen, wp);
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
    if(ninfo > 17) info[17] = bulk ? 0.f : 1.f;
  }
  return 0;
}

/* ---- 3. shadhi's Lab mixing loop -------------------------------------- */

#define p448_min_A (-1.0f)
#define p448_min_B (-1.0f)
#define p448_max_A (1.0f)
#define p448_max_B (1.0f)
#define p448_halfmax (0.5f)
#define p448_lmin (0.0f)
#define p448_lmax (1.0f)
#define p448_doublemax (2.0f * p448_lmax)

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

/* iop/shadhi.c:400-490 verbatim, with the per-chunk intermediates written to
   `trace` instead of dropped. `blur` is the blurred buffer the module's own
   process() produced for this input, so the only thing added is the recording.
   params[0..9] are the committed piece fields in dt_iop_shadhi_data_t order:
   radius, shadows, highlights, whitepoint, compress, shadows_ccorrect,
   highlights_ccorrect, flags, low_approximation, shadhi_algo.
   info[0..8] radius after the clamp, shadows, highlights, whitepoint, compress,
   shadows_ccorrect, highlights_ccorrect, unbound_mask, flags.
   A `trace` row is 12 floats, up to 8 rows per probed pixel (highlight chunks first,
   then shadow chunks): pass (0 highlight, 1 shadow), chunk index, la, lb, lref, href,
   chunk, optrans, ta0 before the overlay, ta0 after the pass clamp, chroma_factor,
   ta1 after the chroma step. */
__declspec(dllexport) int p448_shadhi_mix(const float *in, const float *blur, int w, int h,
                                          const float *params, float *out, const int32_t *probe,
                                          int nprobe, float *trace, float *info, int ninfo)
{
  if(!in || !blur || !out || !params || w <= 0 || h <= 0) return -1;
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

  const float radius_c = fmaxf(0.1f, radius);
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
  if(info)
  {
    if(ninfo > 0) info[0] = radius_c;
    if(ninfo > 1) info[1] = shadows;
    if(ninfo > 2) info[2] = highlights;
    if(ninfo > 3) info[3] = whitepoint;
    if(ninfo > 4) info[4] = compress;
    if(ninfo > 5) info[5] = shadows_ccorrect;
    if(ninfo > 6) info[6] = highlights_ccorrect;
    if(ninfo > 7) info[7] = (float)unbound_mask;
    if(ninfo > 8) info[8] = (float)flags;
  }

  const size_t npixels = (size_t)w * (size_t)h;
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
      const float la = (flags & UNBOUND_HIGHLIGHTS_L) ? ta[0] : CLAMP(ta[0], p448_lmin, p448_lmax);
      float lb = (tb[0] - p448_halfmax) * p448_sign(-highlights) * p448_sign(p448_lmax - la)
                 + p448_halfmax;
      lb = unbound_mask ? lb : CLAMP(lb, p448_lmin, p448_lmax);
      const float lref = copysignf(
          fabsf(la) > low_approximation ? 1.0f / fabsf(la) : 1.0f / low_approximation, la);
      const float href = copysignf(
          fabsf(1.0f - la) > low_approximation ? 1.0f / fabsf(1.0f - la) : 1.0f / low_approximation,
          1.0f - la);
      const float chunk = highlights2 > 1.0f ? 1.0f : highlights2;
      const float optrans = chunk * highlights_xform;
      highlights2 -= 1.0f;

      const float ta0_in = ta[0];
      ta[0] = la * (1.0f - optrans)
              + (la > p448_halfmax
                     ? p448_lmax
                           - (p448_lmax - p448_doublemax * (la - p448_halfmax)) * (p448_lmax - lb)
                     : p448_doublemax * la * lb)
                    * optrans;
      ta[0] = (flags & UNBOUND_HIGHLIGHTS_L) ? ta[0] : CLAMP(ta[0], p448_lmin, p448_lmax);
      const float chroma_factor = (ta[0] * lref * (1.0f - highlights_ccorrect)
                                   + (1.0f - ta[0]) * href * highlights_ccorrect);
      ta[1] = ta[1] * (1.0f - optrans) + (ta[1] + tb[1]) * chroma_factor * optrans;
      ta[1] = (flags & UNBOUND_HIGHLIGHTS_A) ? ta[1] : CLAMP(ta[1], p448_min_A, p448_max_A);
      ta[2] = ta[2] * (1.0f - optrans) + (ta[2] + tb[2]) * chroma_factor * optrans;
      ta[2] = (flags & UNBOUND_HIGHLIGHTS_B) ? ta[2] : CLAMP(ta[2], p448_min_B, p448_max_B);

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
      /* the shadow pass reads the *highlight* L flag, as the source does
         (shadhi.c:461); the dossier calls this out and the trace records it */
      const float la = (flags & UNBOUND_HIGHLIGHTS_L) ? ta[0] : CLAMP(ta[0], p448_lmin, p448_lmax);
      float lb = (tb[0] - p448_halfmax) * p448_sign(shadows) * p448_sign(p448_lmax - la)
                 + p448_halfmax;
      lb = unbound_mask ? lb : CLAMP(lb, p448_lmin, p448_lmax);
      const float lref = copysignf(
          fabsf(la) > low_approximation ? 1.0f / fabsf(la) : 1.0f / low_approximation, la);
      const float href = copysignf(
          fabsf(1.0f - la) > low_approximation ? 1.0f / fabsf(1.0f - la) : 1.0f / low_approximation,
          1.0f - la);
      const float chunk = shadows2 > 1.0f ? 1.0f : shadows2;
      const float optrans = chunk * shadows_xform;
      shadows2 -= 1.0f;

      const float ta0_in = ta[0];
      ta[0] = la * (1.0f - optrans)
              + (la > p448_halfmax
                     ? p448_lmax
                           - (p448_lmax - p448_doublemax * (la - p448_halfmax)) * (p448_lmax - lb)
                     : p448_doublemax * la * lb)
                    * optrans;
      ta[0] = (flags & UNBOUND_SHADOWS_L) ? ta[0] : CLAMP(ta[0], p448_lmin, p448_lmax);
      const float chroma_factor = (ta[0] * lref * shadows_ccorrect
                                   + (1.0f - ta[0]) * href * (1.0f - shadows_ccorrect));
      ta[1] = ta[1] * (1.0f - optrans) + (ta[1] + tb[1]) * chroma_factor * optrans;
      ta[1] = (flags & UNBOUND_SHADOWS_A) ? ta[1] : CLAMP(ta[1], p448_min_A, p448_max_A);
      ta[2] = ta[2] * (1.0f - optrans) + (ta[2] + tb[2]) * chroma_factor * optrans;
      /* the source clamps the shadow b lane with min_A, not min_B (shadhi.c:486) */
      ta[2] = (flags & UNBOUND_SHADOWS_B) ? ta[2] : CLAMP(ta[2], p448_min_A, p448_max_B);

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
