#pragma once

/* `common/math.h` reduced to the macros the toneequal path uses, with the same
 * bodies. Anything the sources do not reference is left out so the header set
 * stays small and readable. */

#include <stddef.h>
#include <math.h>
#include <stdint.h>
#include "common/darktable.h"

#ifndef M_PI
#define M_PI   3.14159265358979323846
#endif
#ifndef M_PI_F
#define M_PI_F 3.14159265358979323846f
#endif
#ifndef M_SQRT2_F
#define M_SQRT2_F 1.41421356237309504880f
#endif
#define DT_2PI_F 6.28318530717958647693f

/* common/math.h:73-84, in this order. `CLAMPF` is NaN-safe on the low side. */
#define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
#define LCLIP(x) ((x < 0) ? 0.0 : (x > 100.0) ? 100.0 : x)
#define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
#define CLAMP(a, mn, mx) ((a) < (mn) ? (mn) : ((a) > (mx) ? (mx) : (a)))

#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX3(a, b, c) MAX(a, MAX(b, c))
#define MIN3(a, b, c) MIN(a, MIN(b, c))
#define ABS(a) ((a) > 0 ? (a) : (-(a)))
#define SIGN(a) ((a) > 0 ? 1 : ((a) < 0 ? -1 : 0))

#define sqrf(a) ((a) * (a))
#define sqf(a) ((a) * (a))
#define fcube(a) ((a) * (a) * (a))
#define interpolatef(a, b, c) ((a) * ((b) - (c)) + (c))

/* common/math.h:295 for_each_channel: over 0..2 for RGB, with an alpha `...`
   variant over 0..3. The toneequal path uses both spellings. */
#define for_each_channel(c) for(int c = 0; c < 3; c++)
#define for_each_channel_4(c) for(int c = 0; c < 4; c++)
#define for_four_channels(c) for(int c = 0; c < 4; c++)
