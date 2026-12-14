#pragma once
#include <malloc.h>
#include <stddef.h>
#include <stdint.h>

/* The s4 build compiles `pseudo_solve`'s two sections as an OpenMP parallel
   region. That outlining is what makes the normal equations bit-exact;
   a serial inline of the same loops is one ulp off. */
#define DT_OMP_STRINGIFY_INNER(x) #x
#define DT_OMP_STRINGIFY(x) DT_OMP_STRINGIFY_INNER(x)
#define DT_OMP_PRAGMA(...) _Pragma(DT_OMP_STRINGIFY(omp __VA_ARGS__))
#define DT_OMP_FOR_SIMD(clauses) DT_OMP_PRAGMA(parallel for simd default(firstprivate) schedule(simd:static) clauses)
#define __DT_CLONE_TARGETS__
#define DT_DEBUG_ALWAYS 0
#define DT_DEBUG_PIPE 0
#define dt_print(...)
#define dt_control_log(...)
#define _(x) x
typedef int gboolean;
#define TRUE 1
#define FALSE 0

static inline void *dt_alloc_aligned(size_t size) { return _aligned_malloc(size, 64); }
#define dt_alloc_align_float(n) ((float *)dt_alloc_aligned((n) * sizeof(float)))
#define dt_free_align(p) _aligned_free(p)
