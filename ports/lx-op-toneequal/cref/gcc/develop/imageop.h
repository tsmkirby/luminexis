#pragma once
/* `common/sse.h` and `develop/imageop.h` are pulled in by the s4 headers for macros this
 * path does not use. The two the filter sources do reference are defined here. */
#include "common/math.h"

#define DT_CACHELINE_BYTES 64
#define DT_IS_ALIGNED(p) (p)
#define dt_simd_memcpy(in, out, n) memcpy((out), (in), (size_t)(n) * sizeof(float))
