#!/bin/sh
# Build the parity reference: darktable 5.6.2's own demosaicing sources, compiled unchanged.
#
# `harness.c` includes `iop/demosaicing/{basics,passthrough,ppg,rcd}.c` straight from the
# darktable tree, so this is the reference implementation by construction - there is no copy to
# drift. Two builds are produced:
#
#   harness_ship.exe   the flags `spikes/s4_dt_build/build/build.ninja` gives demosaic.c,
#                      including `-ffast-math`. This is what produced the captures, and it is
#                      *not* reproducible across gcc versions: it leaves 269 of 85,449 lanes
#                      differing from `rcd-edges-and-fine-detail`, up to 8 ULP, and a different
#                      gcc moves them again.
#   harness_ieee.exe   `-O3 -fno-fast-math`, so every expression is evaluated in the source's
#                      order. This is the parity target: `tests/cref-ieee.json` holds a
#                      SHA-256 of its output per fixture, and the port must reproduce them.
#
# MSYS2's UCRT64 gcc is the toolchain darktable was built with here. From this directory:
#
#   ./build.sh
#   python make_table.py     # rewrites tests/cref-ieee.json from harness_ieee.exe
#   python parity.py         # compares the port's dump.exe against that table
#
# Nothing in `tests/` runs these; the digests are committed.
set -e
SRC=${DT_SRC:-/c/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop/demosaicing}
HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"

gcc -O3 -DNDEBUG -ffast-math -fno-finite-math-only -fexpensive-optimizations -std=c99 \
    -I"$SRC" harness.c -o harness_ship.exe -lm
gcc -O3 -DNDEBUG -ffast-math -fno-finite-math-only -fexpensive-optimizations -std=c99 -fopenmp \
    -DDT_HARNESS_OMP -I"$SRC" harness.c -o harness_omp.exe -lm
gcc -O3 -DNDEBUG -fno-fast-math -std=c99 -I"$SRC" harness.c -o harness_ieee.exe -lm
echo "built harness_ship.exe, harness_omp.exe and harness_ieee.exe"
