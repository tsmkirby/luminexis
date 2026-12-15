#!/usr/bin/env bash
# Build the channelmixerrgb stage-tap oracle. Same math flags as the module.
set -eu
export PATH="/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
B=/c/Dev/LUMINEXIS/spikes/s4_dt_build
S=$B/src/src
INC="-I$B/build/bin -I$S -I$S/external"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null || true)"
INC="$INC -isystem /ucrt64/include/GraphicsMagick"
gcc -DHAVE_CONFIG_H -D_USE_MATH_DEFINES -O3 -fno-fast-math -ffp-contract=off \
  -fno-associative-math -std=c99 -shared \
  $INC c/cmrgb_taps.c -o bin/cmrgb_taps.dll
ls -l bin/cmrgb_taps.dll
