#pragma once
#include "common/darktable.h"

__DT_CLONE_TARGETS__
static inline void dt_simd_memcpy(const float *const restrict in, float *const restrict out, const size_t num_elem)
{
  DT_OMP_FOR_SIMD(aligned(in, out : 64))
  for(size_t k = 0; k < num_elem; k++) out[k] = in[k];
}
