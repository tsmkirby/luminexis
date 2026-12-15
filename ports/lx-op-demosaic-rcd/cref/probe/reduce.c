// What order does gcc's `.REDUC_PLUS` fold a four-lane float vector in?
//
// The port's transcribe of RCD's gradient sums depends on it: the source writes
// `eps + |t1| + |t2| + |t3| + |t4|` and gcc turns the four magnitudes into an SLP vector plus
// `.REDUC_PLUS`, so the answer hinges on the fold's parenthesisation.
//
//     gcc -O3 -ffast-math -fno-finite-math-only -S reduce.c && grep -A6 reduce4 reduce.s
//
// Each value below is chosen so that no two orders give the same float, and the printf prints
// which order the assembly implements.

#include <stdio.h>
#include <math.h>

__attribute__((noinline)) float reduce4(const float a, const float b, const float c,
                                        const float d)
{
  return fabsf(a) + fabsf(b) + fabsf(c) + fabsf(d);
}

__attribute__((noinline)) float reduce3(const float a, const float b, const float c)
{
  return fabsf(a) + fabsf(b) + fabsf(c) + 1e-5f;
}

int main(void)
{
  const float a = 1.0f, b = 1e-8f, c = 1e-8f, d = 1e-8f;
  const float r4 = reduce4(a, b, c, d);
  // ((a+b)+c)+d  = 1.0 + 1e-8 + 1e-8 + 1e-8
  const float left = (((a + b) + c) + d);
  // (a + c) + (b + d)
  const float paired = ((a + c) + (b + d));
  // a + (b + (c + d))
  const float right = (a + (b + (c + d)));
  printf("reduce4    = %.9g\n", r4);
  printf("  left     = %.9g %s\n", left, r4 == left ? "<-- matches" : "");
  printf("  paired   = %.9g %s\n", paired, r4 == paired ? "<-- matches" : "");
  printf("  right    = %.9g %s\n", right, r4 == right ? "<-- matches" : "");
  const float r3 = reduce3(a, b, c);
  printf("reduce3    = %.9g   ((a+b)+c)+eps = %.9g %s\n", r3, ((a + b) + c) + 1e-5f,
         r3 == ((a + b) + c) + 1e-5f ? "<-- matches" : "");
  printf("                     (a+eps)+(b+c) = %.9g %s\n", (a + 1e-5f) + (b + c),
         r3 == (a + 1e-5f) + (b + c) ? "<-- matches" : "");
  return 0;
}
