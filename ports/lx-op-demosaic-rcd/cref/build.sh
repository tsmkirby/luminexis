#!/bin/sh
# Build the parity references.
#
# The gate's oracle is the *shipped object*, not a rebuild at flags we choose:
#
#   cref/shipped.exe   built by `python cref/build_shipped.py` from
#                      `build/lib/darktable/plugins/CMakeFiles/demosaic.dir/introspection_demosaic.c.obj`,
#                      the object P4-37 §1 proved byte-identical to a rebuild from
#                      `cref/build_real_tu.cmd`. `cref/make_table.py` takes the digests in
#                      `tests/cref-ship.json` from it, so
#                      `every_served_fixture_matches_the_reference_source` compares against the
#                      code darktable 5.6.2 runs. This is `docs/PORTING.md`'s "The shipped
#                      object is the oracle".
#
# The three harnesses below are *measurement* aids, not the gate. `harness.c` includes
# darktable 5.6.2's own `iop/demosaicing/*.c` unchanged and compiles them three ways:
#
#   harness_ship.exe   the flags `build.ninja` gives demosaic.c, including `-ffast-math`. On the
#                      windowed captures it is exact with the tile grid at the frame's phase
#                      (`cref/phaseshift_all.py`: 0 of 11,059,200), which is the measurement
#                      behind P4-37 §2.
#   harness_omp.exe    the same with a real `-fopenmp`, so PPG's passes run in parallel the way
#                      the capture did; `cref/omp.py` uses it to show a serial PPG is closer.
#   harness_ieee.exe   `-O3 -fno-fast-math`. Every expression is evaluated in the source's order,
#                      which is what the port did before P4-42. It is kept as the *contrast*
#                      case: `cref/spread.py`, `cref/stack.py` and `cref/whicharith.py` measure
#                      how far source order and the shipped lowering are apart, and
#                      `cref/twoexe.py` compares any two builds lane for lane.
#
# MSYS2's UCRT64 gcc is the toolchain darktable was built with here. From this directory:
#
#   ./build.sh
#   python build_shipped.py   # cref/shipped.exe, the oracle
#   python make_table.py      # rewrites tests/cref-ship.json from cref/shipped.exe
#   python parity.py          # the port's dump.exe against that table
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
echo "for the gate's oracle run: python build_shipped.py && python make_table.py"
