// Is the table model of `rcpss` exact against the hardware?
//
// `cref/probe/vhdiv.c` and `q41div.c` use `_mm_rcp_ss` directly, which is a real instruction but
// not available to the port (`#![forbid(unsafe_code)]`). To transcribe the lowering the port needs
// a safe model of it, so this checks one against the hardware over every bit pattern that matters:
// all normals with a spread of mantissas, plus the extremes.
//
// The model: `rcpss` is a table on the top 12 bits of the mantissa, `rcpt[i] = round(2^23/(2048+i))`
// giving a 12-bit reciprocal, recombined with the exponent. That is the classic published
// description of the instruction; this says whether it is exact on this hardware.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/rcpmodel.exe cref/probe/rcpmodel.c
//     run:   rcpmodel.exe

#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <math.h>
#include <xmmintrin.h>

static uint32_t rcp_tab[2048];
static int tab_ready = 0;

static void build_tab(void)
{
  for (int i = 0; i < 2048; i++) {
    // round(2^23 / (2048 + i)), in [2048, 4096]
    double v = 8388608.0 / (2048.0 + i);
    rcp_tab[i] = (uint32_t)llround(v);
  }
  tab_ready = 1;
}

// The model, in exact integer arithmetic.
static float model(float a)
{
  if (!tab_ready) build_tab();
  uint32_t ia;
  memcpy(&ia, &a, 4);
  uint32_t sign = ia & 0x80000000u;
  uint32_t ax = ia & 0x7fffffffu;
  if (ax == 0) { uint32_t r = sign | 0x7f800000u; float f; memcpy(&f, &r, 4); return f; }
  if (ax >= 0x7f800000u) {
    if (ax > 0x7f800000u) { uint32_t r = ax | 0x00400000u; float f; memcpy(&f, &r, 4); return f; }
    uint32_t r = sign; float f; memcpy(&f, &r, 4); return f;
  }
  int32_t exp = (int32_t)((ax >> 23) & 0xff);
  uint32_t mant = ax & 0x007fffffu;
  // A subnormal input has no implicit leading bit; the hardware treats it as a denormal operand.
  if (exp == 0) { float f; uint32_t r = sign | 0x7f800000u; memcpy(&f, &r, 4); return f; }
  uint32_t idx = mant >> 11;              // top 12 bits of the mantissa
  uint32_t rcpt = rcp_tab[idx];           // [2048, 4096]
  uint32_t res = sign | ((uint32_t)(253 - exp) << 23) | ((rcpt & 0x7ffu) << 12) | 0;
  // `rcpt` is a 12-bit value in [2048,4096); normalise it to a 23-bit mantissa.
  if (rcpt >= 4096u) {
    res = sign | ((uint32_t)(254 - exp) << 23);
  } else {
    res = sign | ((uint32_t)(253 - exp) << 23) | ((rcpt & 0x7ffu) << 12);
  }
  float f;
  memcpy(&f, &res, 4);
  return f;
}

static float hw(float a) { return _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(a))); }

int main(void)
{
  long bad = 0, n = 0;
  // Every exponent, a spread of mantissas, both signs.
  for (uint32_t e = 1; e < 255; e++) {
    for (uint32_t m = 0; m < 0x800000u; m += 8191) {
      for (int s = 0; s < 2; s++) {
        uint32_t bits = (s ? 0x80000000u : 0u) | (e << 23) | m;
        float a; memcpy(&a, &bits, 4);
        float x = model(a), y = hw(a);
        n++;
        if (memcmp(&x, &y, 4)) {
          if (bad < 6)
            printf("  MISMATCH a=%a model=%a hw=%a  (%08x vs %08x)\n", a, x, y,
                   *(uint32_t *)&x, *(uint32_t *)&y);
          bad++;
        }
      }
    }
  }
  // Plus the boundary mantissas of each exponent.
  for (uint32_t e = 1; e < 255; e++)
    for (uint32_t idx = 0; idx < 2048; idx++) {
      uint32_t bits = (e << 23) | (idx << 12);
      float a; memcpy(&a, &bits, 4);
      float x = model(a), y = hw(a);
      n++;
      if (memcmp(&x, &y, 4)) { if (bad < 6) printf("  MISMATCH edge a=%a\n", a); bad++; }
    }
  printf("rcpss table model: %ld mismatches of %ld tested\n", bad, n);
  return 0;
}
