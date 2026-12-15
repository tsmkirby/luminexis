// Is `rcpss(b)` just `1/b` truncated to 12 mantissa bits?
//
// `cref/probe/rcptable.c` proved `rcpss(x) == RCP[mantissa >> 12] * 2^-e` exactly, but that model
// costs a table read and a dozen integer operations per call, which showed up as a 9.7 % pooled
// regression at the two call sites that need it. If the instruction is simply `1/b` with the
// mantissa cut to 12 bits, the transcription is one division plus one mask, which is cheaper than
// what it replaces and needs no table at all.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/rcpsimple.exe cref/probe/rcpsimple.c
//     run:   rcpsimple.exe

#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <xmmintrin.h>

static float hw(float a) { return _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(a))); }

// Candidates: 1/b truncated / rounded to 12 mantissa bits, and the same with the exponent adjusted.
static float trunc12(float b)
{
  volatile float q = 1.0f / b;
  uint32_t u;
  memcpy(&u, (const void *)&q, 4);
  u &= 0xfffff000u;
  float r;
  memcpy(&r, &u, 4);
  return r;
}

static float trunc11(float b)
{
  volatile float q = 1.0f / b;
  uint32_t u;
  memcpy(&u, (const void *)&q, 4);
  u &= 0xfffff800u;
  float r;
  memcpy(&r, &u, 4);
  return r;
}

int main(void)
{
  long n = 0, bad12 = 0, bad11 = 0;
  float first12 = 0, first11 = 0;
  for (uint32_t e = 1; e < 255; e++)
    for (uint32_t i = 0; i < 2048; i++)
      for (int s = 0; s < 2; s++) {
        uint32_t bits = ((uint32_t)(s ? 1u : 0u) << 31) | (e << 23) | (i << 12);
        float a;
        memcpy(&a, &bits, 4);
        float want = hw(a);
        n++;
        float t12 = trunc12(a), t11 = trunc11(a);
        if (memcmp(&want, &t12, 4)) { if (!bad12) first12 = a; bad12++; }
        if (memcmp(&want, &t11, 4)) { if (!bad11) first11 = a; bad11++; }
      }
  printf("trunc12: %ld bad of %ld (first at %a)\n", bad12, n, first12);
  printf("trunc11: %ld bad of %ld (first at %a)\n", bad11, n, first11);
  return 0;
}
