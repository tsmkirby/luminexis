#pragma once

/* The `libdarktable.dll` surface the s4 toneequal sources need, and nothing else.
 *
 * The filter chain is compiled from the real darktable headers
 * (`common/fast_guided_filter.h`, `common/eigf.h`, `common/luminance_mask.h`) and the real
 * sources (`common/box_filters.cc`, `common/gaussian.c`) against these shims, with the s4
 * Release flags. That is deliberate and it is the point of this file set: see
 * `src/gcc/kernels.cc` for why the pixel kernels cannot be hand-written Rust, and
 * `docs/tasks/P4-28-result.md` for the measurement that closed the question.
 *
 * The definitions here are the ones `common/darktable.c` and `common/darktable.h` provide, cut
 * down to what the toneequal path reaches.
 */

#include <float.h>
#include <limits.h>
#include <malloc.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif

/* --- OpenMP spellings (`common/darktable.h:130-190`). `DT_OMP_PRAGMA` already supplies the
       `omp` token, so the clauses below must not repeat it — exactly as darktable spells them. */
#define DT_OMP_STRINGIFY_INNER(x) #x
#define DT_OMP_STRINGIFY(x) DT_OMP_STRINGIFY_INNER(x)
#define DT_OMP_PRAGMA(...) _Pragma(DT_OMP_STRINGIFY(omp __VA_ARGS__))

#ifdef _OPENMP
#define DT_OMP_SIMD(...) DT_OMP_PRAGMA(simd __VA_ARGS__)
#define DT_OMP_DECLARE_SIMD(...) DT_OMP_PRAGMA(declare simd __VA_ARGS__)
#define DT_OMP_FOR(...) DT_OMP_PRAGMA(parallel for default(firstprivate) schedule(static) __VA_ARGS__)
#define DT_OMP_FOR_SIMD(...) \
  DT_OMP_PRAGMA(parallel for simd default(firstprivate) schedule(simd : static) __VA_ARGS__)
#define DT_OMP_PRAGMA_PARALLEL_SECTIONS DT_OMP_PRAGMA(parallel sections)
#define DT_OMP_PRAGMA_SECTION DT_OMP_PRAGMA(section)
#else
#define DT_OMP_SIMD(...)
#define DT_OMP_DECLARE_SIMD(...)
#define DT_OMP_FOR(...)
#define DT_OMP_FOR_SIMD(...)
#define DT_OMP_PRAGMA_PARALLEL_SECTIONS
#define DT_OMP_PRAGMA_SECTION
#endif

#define __DT_CLONE_TARGETS__

/* `common/darktable.h:186-200`: the clause spellings the sources use, so their `default(none)`
   parallel regions still name every variable. */
#define dt_omp_firstprivate(...) firstprivate(__VA_ARGS__)
#define dt_omp_shared(...) shared(__VA_ARGS__)
#define dt_omp_lastprivate(...) lastprivate(__VA_ARGS__)
#define dt_omp_reduction(...) reduction(__VA_ARGS__)
#define dt_omp_schedule(...) schedule(__VA_ARGS__)
#define dt_omp_collapse_nowait(...) collapse(__VA_ARGS__)

/* --- logging: compiled out, as Release leaves them. ------------------------- */
#define DT_DEBUG_ALWAYS 0
#define DT_DEBUG_PIPE 0
#define dt_print(...) do {} while(0)
#define dt_control_log(...) do {} while(0)
#define dt_print_ext(...) do {} while(0)
#define _(x) x

#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif

typedef int gboolean;

typedef float dt_aligned_pixel_t[4] __attribute__((aligned(64)));

#define DT_ALIGNED_ARRAY __attribute__((aligned(64)))
#define DT_ALIGNED_PIXEL __attribute__((aligned(16)))
#define DT_CACHELINE_BYTES 64
#define DT_IS_ALIGNED(p) (p)
#define PREFETCH_NTA(p) ((void)0)

static inline size_t dt_round_size(const size_t size, const size_t alignment)
{
  return ((size % alignment) == 0) ? size : ((size - 1) / alignment + 1) * alignment;
}

/* `common/darktable.c:dt_alloc_aligned`: cacheline-aligned, size rounded up. */
static inline void *dt_alloc_aligned(const size_t size)
{
  const size_t alignment = DT_CACHELINE_BYTES;
  const size_t aligned_size = dt_round_size(size, alignment);
  return _aligned_malloc(aligned_size, alignment);
}
static inline void dt_free_align(void *mem) { _aligned_free(mem); }

#define dt_alloc_align_float(n) ((float *)dt_alloc_aligned((size_t)(n) * sizeof(float)))
#define dt_calloc_align_float(n) ((float *)dt_alloc_aligned(((size_t)(n) * sizeof(float) + 63) & ~(size_t)63))

static inline int dt_get_num_threads(void)
{
#ifdef _OPENMP
  extern int omp_get_max_threads(void);
  const int n = omp_get_max_threads();
  return n > 0 ? n : 1;
#else
  return 1;
#endif
}
static inline int dt_get_thread_num(void)
{
#ifdef _OPENMP
  extern int omp_get_thread_num(void);
  return omp_get_thread_num();
#else
  return 0;
#endif
}

/* `common/darktable.h:832-876`, verbatim apart from the `dt_calloc_perthread` body. */
static inline void *dt_alloc_perthread(const size_t n, const size_t objsize, size_t *padded_size)
{
  const size_t alloc_size = n * objsize;
  const size_t cache_lines = (alloc_size + DT_CACHELINE_BYTES - 1) / DT_CACHELINE_BYTES;
  *padded_size = DT_CACHELINE_BYTES * cache_lines / objsize;
  return dt_alloc_aligned(*padded_size * (size_t)dt_get_num_threads() * objsize);
}
static inline float *dt_alloc_perthread_float(const size_t n, size_t *padded_size)
{
  return (float *)dt_alloc_perthread(n, sizeof(float), padded_size);
}
#define dt_get_perthread(buf, padsize) DT_IS_ALIGNED((buf) + ((padsize) * dt_get_thread_num()))
#define dt_get_bythread(buf, padsize, tnum) DT_IS_ALIGNED((buf) + ((padsize) * (tnum)))

#define dt_unreachable_codepath() abort()
#define ROUNDUP(a, b) ((((a) + (b) - 1) / (b)) * (b))

/* `copy_pixel` (`develop/imageio.h` shape): four floats. */
static inline void copy_pixel(float *const __restrict__ out, const float *const __restrict__ in)
{
  for(int k = 0; k < 4; k++) out[k] = in[k];
}
static inline void copy_pixel_aligned(float *const __restrict__ out, const float *const __restrict__ in)
{
  for(int k = 0; k < 4; k++) out[k] = in[k];
}

/* `dt_iop_image_copy` (`develop/imageop.h`). */
static inline void dt_iop_image_copy(float *const __restrict__ out, const float *const __restrict__ in,
                                     const size_t n)
{
  memcpy(out, in, n * sizeof(float));
}

/* `dt_iop_roi_t` (`develop/imageop.h`), field order and types as the module reads them. */
typedef struct dt_iop_roi_t
{
  int x, y;
  int width, height;
  float scale;
} dt_iop_roi_t;

#ifdef __cplusplus
}
#endif
