#!/usr/bin/env bash
# P4-45: build and run the fit-lowering probes and the layout probe.
#
#   p445_fit.c   the source's own `dt_iop_estimate_exp`, built with the s4 command line,
#                printing the coefficients for a captured shaper LUT;
#   p445_fit2.c  the candidate readings of `g` (association x divide-vs-reciprocal) against
#                a captured triple;
#   p445_fit4.c  one term: `logf(a)/logf(b)` divided versus reciprocated;
#   p445_fit5.c  the whole fit with the reciprocal, for every built-in's LUT.
#
# usage: bash tools/module_oracle/p445/p445_fit.sh [lut.f32]
set -eu
export PATH="/c/msys64/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
LUT=${1:-/c/Dev/LUMINEXIS/ports/fixtures/colorout/builtins-t1i0.lut.f32}
FAST="-O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations"
SLOW="-O0 -fno-fast-math"
gcc -std=c99 $FAST -D_USE_MATH_DEFINES c/p445_fit.c -o work/p445_fit.exe -lm
gcc -std=c99 $SLOW -D_USE_MATH_DEFINES c/p445_fit2.c -o work/p445_fit2.exe -lm
gcc -std=c99 $FAST -D_USE_MATH_DEFINES c/p445_fit4.c -o work/p445_fit4.exe -lm
gcc -std=c99 $SLOW -D_USE_MATH_DEFINES c/p445_fit5.c -o work/p445_fit5.exe -lm
echo "== the source's own dt_iop_estimate_exp, s4 flags, $LUT"
./work/p445_fit.exe "$LUT"
echo "== candidate readings of g against 3ee1ae78"
./work/p445_fit2.exe "$LUT" 3ee1ae78
echo "== the third term: divided versus reciprocated"
./work/p445_fit4.exe "$LUT"
echo "== the whole fit with the reciprocal"
./work/p445_fit5.exe "$LUT"
