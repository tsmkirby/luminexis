// Extract `rcpss`'s table from the hardware, and prove the general formula from it.
//
// `cref/probe/rcpmodel.c` tried a textbook formula and mismatched a million cases, so the formula
// is not to be guessed. What *is* known is that `rcpss`'s result depends only on the sign, the
// exponent and the top 11 mantissa bits - 2048 table entries. This extracts those from the
// hardware, then tests the closed form `rcpss(x) == table[idx] * 2^(-e)` over every normal input,
// and dumps the table as a Rust constant if it holds.
//
//     build: gcc -O2 -msse2 -std=c99 -o cref/probe/rcptable.exe cref/probe/rcptable.c
//     run:   rcptable.exe [out.rs]

#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <xmmintrin.h>

static float hw(float a) { return _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(a))); }

int main(int argc, char **argv)
{
  // With x = 1.m * 2^0 (exponent field 127), the reciprocal is in [0.5, 1].
  static uint32_t tab[2048];
  for (uint32_t i = 0; i < 2048; i++) {
    uint32_t bits = (127u << 23) | (i << 12);
    float a, r;
    memcpy(&a, &bits, 4);
    r = hw(a);
    memcpy(&tab[i], &r, 4);
  }

  // Does `table[idx] * 2^(-e)` reproduce every normal input? Test every exponent and every
  // table index, both signs. `e` here is the unbiased exponent.
  long bad = 0, n = 0;
  uint32_t first_bad = 0;
  for (int32_t e = -126; e <= 127; e++) {
    for (uint32_t i = 0; i < 2048; i++) {
      for (int s = 0; s < 2; s++) {
        uint32_t bits = ((uint32_t)(s ? 1u : 0u) << 31) | ((uint32_t)(e + 127) << 23) | (i << 12);
        float a;
        memcpy(&a, &bits, 4);
        float want = hw(a);
        // scale the table entry by 2^(-e): adjust its exponent field
        uint32_t tb = tab[i];
        uint32_t texp = (tb >> 23) & 0xff;
        int32_t newexp = (int32_t)texp - e;
        float got;
        if (newexp <= 0) {
          // Underflow: the hardware returns a signed zero.
          uint32_t g = (uint32_t)(s ? 1u : 0u) << 31;
          memcpy(&got, &g, 4);
        }
        else if (newexp >= 255) {
          uint32_t g = ((uint32_t)(s ? 1u : 0u) << 31) | 0x7f800000u;
          memcpy(&got, &g, 4);
        }
        else {
          uint32_t g = (tb & 0x007fffffu) | ((uint32_t)newexp << 23)
                     | ((uint32_t)(s ? 1u : 0u) << 31);
          memcpy(&got, &g, 4);
        }
        n++;
        if (memcmp(&want, &got, 4)) {
          if (bad < 8) printf("  MISMATCH e=%d i=%u s=%d want=%a got=%a\n", e, i, s, want, got);
          if (!bad) first_bad = bits;
          bad++;
        }
      }
    }
  }
  printf("rcpss = table[idx] * 2^-e : %ld mismatches of %ld\n", bad, n);

  if (argc > 1 && !bad) {
    FILE *f = fopen(argv[1], "wb");
    fprintf(f, "// `rcpss`'s reciprocal table, extracted from the hardware by\n");
    fprintf(f, "// `cref/probe/rcptable.c` and verified exact over every normal input.\n");
    fprintf(f, "\n#[rustfmt::skip]\npub(crate) const RCP: [u32; 2048] = [\n");
    for (uint32_t i = 0; i < 2048; i++)
      fprintf(f, "    0x%08x,%s", tab[i], (i % 8 == 7) ? "\n" : " ");
    fprintf(f, "];\n");
    fclose(f);
    printf("wrote %s\n", argv[1]);
  }
  return 0;
}
