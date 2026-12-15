/* The radial-basis normal-equation solve from `toneequal.c` `commit_params`
 * (`:1626-1638`) and `iop/choleski.h` (`:248-339`), compiled from the darktable
 * source with the s4 Release flags.
 *
 * Why this is C and not Rust: `_transpose_dot_matrix` fills the lower triangle of
 * A'A from a 9x8 A, and GCC vectorises that loop with `mulps`/`addps` plus a
 * horizontal reduction, so the `f32` summation order is a property of this
 * translation unit. A scalar Rust transcription that sums k = 0..8 in order is
 * a different real number, and the eight factors it produces are visibly
 * different. This is the same finding as P4-11's colorequal LUTs
 * (`docs/tasks/P4-11-result.md` "Why the pixels move"): the documented way to
 * keep gate 1 at tolerance 0 is to compile the source unchanged.
 *
 * Everything else on the commit path - the parameter copies, `blending * 0.01f`,
 * `1/feathering`, `exp2f` of the boosts, the band gains and the 80,001-entry
 * correction LUT - is plain scalar and lives in Rust (`src/lut.rs`).
 *
 * Copyright (C) 2019-2026 darktable developers. GPL-3.0-or-later.
 */

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "common/darktable.h"

/* Travels with this object so dependents delay-load libgomp. */
__attribute__((section(".drectve"), used))
static const char lx_delay_gomp[] = " -DELAYLOAD:libgomp-1.dll -defaultlib:delayimp ";

#define PIXEL_CHAN 8
#define CHANNELS 9
#define LUT_RESOLUTION 10000
#define MIN_FLOAT 1.52587890625e-05f

static const float centers_ops[PIXEL_CHAN] DT_ALIGNED_ARRAY
  = {-56.0f / 7.0f, -48.0f / 7.0f, -40.0f / 7.0f, -32.0f / 7.0f,
     -24.0f / 7.0f,  -16.0f / 7.0f,  -8.0f / 7.0f,  0.0f / 7.0f};

static const float centers_params[CHANNELS] DT_ALIGNED_ARRAY
  = {-8.0f, -7.0f, -6.0f, -5.0f, -4.0f, -3.0f, -2.0f, -1.0f, 0.0f};

/* --- iop/toneequal.c:748-767 ------------------------------------------------ */

static inline float gaussian_denom(const float sigma) { return 2.0f * sigma * sigma; }

static inline float gaussian_func(const float radius, const float denominator)
{
  return expf(-radius * radius / denominator);
}

static inline float fast_clamp(const float value, const float bottom, const float top)
{
  return fmaxf(fminf(value, top), bottom);
}

/* --- iop/toneequal.c:778-801 (the per-pixel correction, LUT domain) --------- */

static inline float pixel_correction(const float exposure,
                                     const float *const restrict factors,
                                     const float sigma)
{
  float result = 0.0f;
  const float gauss_denom = gaussian_denom(sigma);
  const float expo = fast_clamp(exposure, -8.0f, 0.0f);

  DT_OMP_SIMD(aligned(centers_ops, factors : 64) safelen(PIXEL_CHAN) reduction(+ : result))
  for(int i = 0; i < PIXEL_CHAN; ++i)
    result += gaussian_func(expo - centers_ops[i], gauss_denom) * factors[i];

  return fast_clamp(result, 0.25f, 4.0f);
}

/* --- iop/toneequal.c:1379-1392 --------------------------------------------- */

static inline void build_interpolation_matrix(float A[CHANNELS * PIXEL_CHAN], const float sigma)
{
  const float gauss_denom = gaussian_denom(sigma);

  DT_OMP_SIMD(aligned(A, centers_ops, centers_params : 64) collapse(2))
  for(int i = 0; i < CHANNELS; ++i)
    for(int j = 0; j < PIXEL_CHAN; ++j)
      A[i * PIXEL_CHAN + j] = gaussian_func(centers_params[i] - centers_ops[j], gauss_denom);
}

/* --- iop/choleski.h:88-245 ------------------------------------------------- */

static inline gboolean _choleski_decompose(const float *const restrict A, float *const restrict L,
                                           size_t n, const gboolean verbose)
{
  (void)verbose;
  if(A[0] <= 0.0f) return FALSE;

  gboolean valid = TRUE;

  for(size_t i = 0; i < n; i++)
    for(size_t j = 0; j < (i + 1); j++)
    {
      float sum = 0.0f;

      for(size_t k = 0; k < j; k++)
        sum += L[i * n + k] * L[j * n + k];

      if(i == j)
      {
        const float temp = A[i * n + i] - sum;

        if(temp < 0.0f)
        {
          valid = FALSE;
          L[i * n + j] = NAN;
        }
        else
          L[i * n + j] = sqrtf(A[i * n + i] - sum);
      }
      else
      {
        const float temp = L[j * n + j];

        if(temp == 0.0f)
        {
          valid = FALSE;
          L[i * n + j] = NAN;
        }
        else
          L[i * n + j] = (A[i * n + j] - sum) / temp;
      }
    }

  return valid;
}

static inline gboolean _triangular_descent(const float *const restrict L, const float *const restrict y,
                                           float *const restrict b, const size_t n, const gboolean verbose)
{
  (void)verbose;
  gboolean valid = TRUE;

  for(size_t i = 0; i < n; ++i)
  {
    float sum = y[i];
    for(size_t j = 0; j < i; ++j)
      sum -= L[i * n + j] * b[j];

    const float temp = L[i * n + i];

    if(temp != 0.0f)
      b[i] = sum / temp;
    else
    {
      b[i] = NAN;
      valid = FALSE;
    }
  }
  return valid;
}

static inline gboolean _triangular_ascent(const float *const restrict L, const float *const restrict b,
                                          float *const restrict x, const size_t n, const gboolean verbose)
{
  (void)verbose;
  gboolean valid = TRUE;

  for(int i = (int)(n - 1); i > -1; --i)
  {
    float sum = b[i];
    for(int j = (int)(n - 1); j > i; --j)
      sum -= L[j * n + i] * x[j];

    const float temp = L[i * n + i];
    if(temp != 0.0f)
      x[i] = sum / temp;
    else
    {
      x[i] = NAN;
      valid = FALSE;
    }
  }
  return valid;
}

static inline gboolean _solve_hermitian(const float *const restrict A, float *const restrict y,
                                        const size_t n, const gboolean verbose)
{
  float *const restrict x = dt_alloc_align_float(n);
  float *const restrict L = dt_alloc_align_float(n * n);

  if(!x || !L)
  {
    dt_free_align(x);
    dt_free_align(L);
    return FALSE;
  }

  gboolean valid = FALSE;

  valid = _choleski_decompose(A, L, n, verbose);
  if(valid) valid = _triangular_descent(L, y, x, n, verbose);
  if(valid) valid = _triangular_ascent(L, x, y, n, verbose);

  dt_free_align(x);
  dt_free_align(L);

  return valid;
}

/* iop/choleski.h:248-265 */
static inline void _transpose_dot_matrix(const float *const restrict A, float *const restrict A_square,
                                         const size_t m, const size_t n)
{
  for(size_t i = 0; i < n; ++i)
    for(size_t j = 0; j < (i + 1); ++j)
    {
      float sum = 0.0f;
      for(size_t k = 0; k < m; ++k)
        sum += A[k * n + i] * A[k * n + j];

      A_square[i * n + j] = sum;
    }
}

/* iop/choleski.h:269-294 */
static inline void _transpose_dot_vector(const float *const restrict A, const float *const restrict y,
                                         float *const restrict y_square, const size_t m, const size_t n)
{
  for(size_t i = 0; i < n; ++i)
  {
    float sum = 0.0f;
    for(size_t k = 0; k < m; ++k)
      sum += A[k * n + i] * y[k];

    y_square[i] = sum;
  }
}

/* iop/choleski.h:288-340 */
static inline gboolean pseudo_solve(float *const restrict A, float *const restrict y, const size_t m,
                                    const size_t n, const gboolean verbose)
{
  if(m < n || n < 2 || m < 2) return FALSE;

  float *const restrict A_square = dt_alloc_align_float(n * n);
  float *const restrict y_square = dt_alloc_align_float(n);

  if(!A_square || !y_square)
  {
    dt_free_align(A_square);
    dt_free_align(y_square);
    return FALSE;
  }

  DT_OMP_PRAGMA(parallel sections)
  {
    DT_OMP_PRAGMA(section)
    {
      _transpose_dot_matrix(A, A_square, m, n);
    }
    DT_OMP_PRAGMA(section)
    {
      _transpose_dot_vector(A, y, y_square, m, n);
    }
  }

  const gboolean valid = _solve_hermitian(A_square, y_square, n, verbose);
  if(valid)
  {
    for(size_t k = 0; k < n; k++) y[k] = y_square[k];
  }

  dt_free_align(y_square);
  dt_free_align(A_square);

  return valid;
}

/* --- iop/toneequal.c:1224-1243 -------------------------------------------- */

/* `compute_correction_lut`, the real source. Compiled here rather than written out in Rust
   because the DLL's version is a *folded* form of it: GCC keeps `(float)j * 1e-4f` and subtracts
   constant `8 + center` offsets, multiplies by a hoisted reciprocal of the Gaussian denominator,
   and reduces the eight products as `((t4+t5)+(t6+t7)) + ((t0+t1)+(t2+t3))`
   (`compute_correction_lut._omp_fn.0`, `0x1f0ff7ad0-0x1f0ff7c50`). Those are optimiser
   identities, not source text; compiling the source with the same flags reproduces them without
   anyone having to re-derive them. */
void lx_toneequal_correction_lut(float *restrict lut, const float sigma,
                                 const float *const restrict factors)
{
  const float gauss_denom = gaussian_denom(sigma);

  DT_OMP_FOR(shared(centers_ops))
  for(int j = 0; j <= LUT_RESOLUTION * PIXEL_CHAN; j++)
  {
    const float exposure = (float)j / (float)LUT_RESOLUTION + (-8.0f);
    float result = 0.0f;
    for(int i = 0; i < PIXEL_CHAN; i++)
      result += gaussian_func(exposure - centers_ops[i], gauss_denom) * factors[i];
    lut[j] = fast_clamp(result, 0.25f, 4.0f);
  }
}

/* --- the entry point ------------------------------------------------------ */

/* `gains` are the nine `exp2f(ev)` band factors in -8..0 EV order; `out` receives
   the eight radial-basis coefficients `d->factors`. `ok` is `pseudo_solve`'s
   status, which headless `commit_params` ignores (it copies the first eight
   slots whatever they hold). */
void lx_toneequal_factors(const float *gains, const float smoothing, float *out, int *ok)
{
  float factors[CHANNELS] DT_ALIGNED_ARRAY;
  float A[CHANNELS * PIXEL_CHAN] DT_ALIGNED_ARRAY;

  for(int i = 0; i < CHANNELS; i++) factors[i] = gains[i];

  build_interpolation_matrix(A, smoothing);
  *ok = pseudo_solve(A, factors, CHANNELS, PIXEL_CHAN, TRUE) ? 1 : 0;

  for(int i = 0; i < PIXEL_CHAN; i++) out[i] = factors[i];
}

/* The GUI-only `update_curve_lut` path also asks `pixel_correction` for the graph
   curve; the tests read it to pin `fast_clamp` and the 8-term sum. */
float lx_toneequal_pixel_correction(const float exposure, const float *factors, const float sigma)
{
  return pixel_correction(exposure, factors, sigma);
}

/* Exposed so a test can check the matrix itself against a Rust build of it. */
void lx_toneequal_matrix(const float sigma, float *out)
{
  build_interpolation_matrix(out, sigma);
}
