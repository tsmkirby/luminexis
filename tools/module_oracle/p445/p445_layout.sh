#!/usr/bin/env bash
# P4-45: build and run the layout probe.
#
# `common/dttypes.h` needs glib's include path, which is all this probe asks of the s4 tree.
# The numbers it prints are the ones `dtbridge.c` asserts with `_Static_assert`.
#
# usage: bash tools/module_oracle/p445/p445_layout.sh
set -eu
export PATH="/c/msys64/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
S=/c/Dev/LUMINEXIS/spikes/s4_dt_build/src/src
gcc -O2 -std=gnu99 -I"$S" $(pkg-config --cflags glib-2.0 gobject-2.0) \
  c/p445_layout.c -o work/p445_layout.exe
./work/p445_layout.exe
