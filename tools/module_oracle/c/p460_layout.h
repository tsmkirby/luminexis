/* SPDX-License-Identifier: GPL-3.0-or-later */
/* Offsets in the installed s4 debug records. build_p460.sh checks them against
   the actual module declarations using the pinned source and build flags. */
#define P460_CB_SIZE 256
#define P460_CB_LUT 168
#define P460_CB_MAX_CHROMA 176
#define P460_CB_CHECKER 192
#define P460_CB_FORMULA 224
#define P460_CB_CHECKER_SIZE 232
#define P460_CB_VALID 240
#define P460_CB_PROFILE 248

#define P460_RGB_SIZE 0xc0458
#define P460_RGB_PARAMS 0xc0000
#define P460_RGB_CURVES 0xc0208
#define P460_RGB_COEFFS 0xc0220
#define P460_RGB_FLAGS 0xc0244
#define P460_RGB_PROFILE 0xc0250
#define P460_RGB_FILENAME 0xc0254

#define P460_ABI(T, bytes, alignment) \
  _Static_assert(sizeof(T) == (bytes) && _Alignof(T) == (alignment), #T " ABI")
#define P460_OFFSET(T, field, offset) \
  _Static_assert(offsetof(T, field) == (offset), #T "." #field " offset")
