/* The instruction-sensitive half of the toneequal port.
 *
 * Compiled here, from the darktable sources copied verbatim under `src/gcc/`:
 *
 *   common/luminance_mask.h    the seven estimators (called once per `method` value)
 *   common/fast_guided_filter.h  `variance_analyse`, `quantize`, both `apply_linear_blending`
 *                                forms and the bilinear resampler
 *   common/eigf.h              the two surface blurs and the EIGF statistics
 *   common/gaussian.c          `dt_gaussian_mean_blur`, the IIR blur `eigf.h` uses
 *
 * The shim headers around them provide only what `libdarktable.dll` would have provided.
 *
 * # Why these are compiled rather than transcribed
 *
 * The pixel kernels divide and take square roots, and the s4 build lowers both to the SSE
 * *approximations* with a single Newton-Raphson step:
 *
 *   variance_analyse      `rcpps`   + `(r+r) - r*(x*r)`          (0x1f0ff3dac-0x1f0ff3dc0)
 *   eigf_blending         `rcpps`   + one step                   (0x1f0ff14f0-0x1f0ff1510)
 *                         `rsqrtps` + `(x*r) + 3 - x*r*y`-style    (0x1f0ff152d-0x1f0ff1549)
 *   apply_linear_blending
 *     _w_geomean          `rsqrtps` + one step                   (0x1f0ff46c9, 0x1f0ff4720)
 *
 * `rcpps` and `rsqrtps` are 12-bit approximations of the reciprocal and reciprocal root. Their
 * results are not IEEE operations; they are defined only as "this instruction on this CPU", and
 * the refinement step then amplifies whatever the approximation returned. A Rust transcription
 * cannot reproduce them without emitting the same instructions and the same register schedule,
 * and P4-11 measured exactly that failure mode on colorequal: pixels that differ in the last bits
 * across the whole image, from a kernel whose *source* was transcribed faithfully.
 *
 * So those kernels are not transcribed. They are compiled from the source, in one translation
 * unit, with the flags the DLL was built with, and called from Rust. Everything whose arithmetic
 * *is* exact is Rust: the parameter block, `commit_params`'s scalar assignments, the band gains,
 * the radial-basis solve's inputs, `modify_roi_in`, the estimators' association, the LUT lookup,
 * `display_luminance_mask`, `dt_box_mean` (`src/boxfilter.rs`) and the whole dispatch.
 *
 * Copyright (C) 2019-2026 darktable developers. GPL-3.0-or-later.
 */

#include "common/extra_optimizations.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "common/darktable.h"
#include "common/math.h"

#include "common/box_filters.h"
#include "common/eigf.h"
#include "common/fast_guided_filter.h"
#include "common/luminance_mask.h"

/* `common/box_filters.cc` is NOT compiled. `dt_box_mean` is provided by `src/boxfilter.rs`, which
 * reproduces the shipped object's lowering exactly — a scalar `divss` reciprocal hoisted out of
 * the lane loop and multiplied in per lane — and is pinned against the guided-filter fixtures.
 * Keeping one implementation means the compiled `variance_analyse` below and the module's own
 * tests consume identical values, so the name the darktable headers expect is a forwarder to the
 * Rust function rather than a second compiled copy. */
void lx_te_dt_box_mean(float *const buf, const size_t height, const size_t width, const uint32_t ch,
                       const size_t radius, const uint32_t iterations);

void dt_box_mean(float *const buf, const size_t height, const size_t width, const uint32_t ch,
                 const size_t radius, const uint32_t iterations)
{
  lx_te_dt_box_mean(buf, height, width, ch, radius, iterations);
}

/* Travels with this object so dependents delay-load libgomp. */
__attribute__((section(".drectve"), used))
static const char lx_delay_gomp[] = " -DELAYLOAD:libgomp-1.dll -defaultlib:delayimp ";

/* --- common/fast_guided_filter.h:233-265 (`quantize`) --------------------- */

/* `sampling == 0` is a plain copy and `sampling == 1` the whole-EV fast track; both are handled
   inside the source. */
void lx_te_quantize(const float *image, float *out, size_t num_elem, float sampling, float clip_min,
                    float clip_max)
{
  quantize(image, out, num_elem, sampling, clip_min, clip_max);
}

/* --- the two surface blurs ------------------------------------------------ */

void lx_te_fast_surface_blur(float *image, size_t width, size_t height, int radius, float feathering,
                             int iterations, int blending, float scale, float quantization,
                             float quantize_min, float quantize_max)
{
  fast_surface_blur(image, width, height, radius, feathering, iterations,
                    (dt_iop_guided_filter_blending_t)blending, scale, quantization, quantize_min,
                    quantize_max);
}

void lx_te_fast_eigf_surface_blur(float *image, size_t width, size_t height, float sigma,
                                  float feathering, int iterations, int blending, float scale,
                                  float quantization, float quantize_min, float quantize_max)
{
  fast_eigf_surface_blur(image, width, height, sigma, feathering, iterations,
                         (dt_iop_guided_filter_blending_t)blending, scale, quantization,
                         quantize_min, quantize_max);
}

/* --- common/fast_guided_filter.h:94-153 and 155-232 ----------------------- */

void lx_te_interpolate_bilinear(const float *in, size_t width_in, size_t height_in, float *out,
                                size_t width_out, size_t height_out, size_t ch)
{
  interpolate_bilinear(in, width_in, height_in, out, width_out, height_out, ch);
}

void lx_te_variance_analyse(const float *guide, const float *mask, float *ab, size_t width,
                            size_t height, int radius, float feathering)
{
  variance_analyse(guide, mask, ab, width, height, radius, feathering);
}

void lx_te_apply_linear_blending(float *image, const float *ab, size_t num_elem)
{
  apply_linear_blending(image, ab, num_elem);
}

void lx_te_apply_linear_blending_w_geomean(float *image, const float *ab, size_t num_elem)
{
  apply_linear_blending_w_geomean(image, ab, num_elem);
}

/* --- common/gaussian.c (`dt_gaussian_mean_blur`, `gaussian.h:62-78`) ------ */

void lx_te_gaussian_mean_blur(float *buf, int width, int height, int ch, float sigma)
{
  dt_gaussian_mean_blur(buf, width, height, ch, sigma);
}

/* Temporary primitive entry points while replacing the EIGF orchestration. */
void lx_te_eigf_variance(const float *guide, const float *mask, float *out,
                         size_t width, size_t height, float sigma)
{
  eigf_variance_analysis(guide, mask, out, width, height, sigma);
}
void lx_te_eigf_variance_no_mask(const float *guide, float *out,
                                 size_t width, size_t height, float sigma)
{
  eigf_variance_analysis_no_mask(guide, out, width, height, sigma);
}
