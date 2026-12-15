#!/usr/bin/env bash
# P4-45: build and run the PQ/HLG probes.
#   p445_pq_fast / p445_pq_slow compare a shipped-flag and a source-text build of
#   darktable's own grid, to place the residual;
#   p445_pq2 is the transcribed shipped lowering, built without -ffast-math
#   because the forms are already the lowered ones.
set -eu
export PATH="/c/msys64/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
INC="-Ic $(pkg-config --cflags lcms2)"
LIB="$(pkg-config --libs lcms2)"
FAST="-O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations"
SLOW="-O0 -fno-fast-math"
gcc -std=c99 $FAST $INC c/p445_pq.c -o work/p445_pq_fast.exe $LIB -lm
gcc -std=c99 $SLOW $INC c/p445_pq.c -o work/p445_pq_slow.exe $LIB -lm
gcc -std=c99 $SLOW $INC c/p445_pq2.c -o work/p445_pq2.exe $LIB -lm
echo "== shipped flags ($FAST)"
./work/p445_pq_fast.exe --dump work/p445_pq_fast.bin
echo "== source text ($SLOW)"
./work/p445_pq_slow.exe --dump work/p445_pq_slow.bin
echo "== transcribed shipped lowering (no -ffast-math)"
./work/p445_pq2.exe --dump work/p445_pq2.bin
