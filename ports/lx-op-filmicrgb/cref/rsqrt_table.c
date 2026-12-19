/* SPDX-License-Identifier: GPL-3.0-or-later */
#include <stdint.h>
#include <stdio.h>
#include <xmmintrin.h>
static uint32_t rsqrt(uint32_t bits) {
  union { uint32_t u; float f; } x={.u=bits}, r;
  r.f=_mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x.f)));
  return r.u;
}
int main(void) {
  uint32_t table[2][2048];
  for(unsigned parity=0; parity<2; parity++) {
    unsigned exp=127+parity;
    for(unsigned i=0;i<2048;i++) table[parity][i]=rsqrt((exp<<23)|(i<<12));
    for(unsigned mant=0;mant<0x800000;mant++)
      if(rsqrt((exp<<23)|mant)!=table[parity][mant>>12]) return 1;
  }
  for(unsigned exp=1;exp<255;exp++) {
    unsigned parity=(exp+1)%2, base=127+parity;
    int shift=((int)base-(int)exp)/2;
    for(unsigned i=0;i<2048;i++) {
      uint32_t expected=table[parity][i]+shift*0x800000;
      if(rsqrt((exp<<23)|(i<<12))!=expected) return 2;
    }
  }
  puts("// Intel RSQRTSS table, verified over all mantissas at exponents 127 and 128, and all indices at every normal exponent.");
  puts("const RSQRT: [[u32; 2048]; 2] = [");
  for(unsigned parity=0;parity<2;parity++) {
    puts("    [");
    for(unsigned i=0;i<2048;i++) { if(i%8==0) printf("        "); printf("0x%08x,",table[parity][i]); if(i%8==7) puts(""); else printf(" "); }
    puts("    ],");
  }
  puts("];");
  return 0;
}
