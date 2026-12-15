#!/usr/bin/env bash
# P4-48: the tap cross-check. Builds the tap TU into an executable that ALSO reaches
# the shipped copy of each helper through libdarktable.dll, so the two objects are
# compared in one process (this is the P4-36/Rev4-vs-Rev7 question, answered
# explicitly rather than assumed).
set -eu
export PATH="/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
B=/c/Dev/LUMINEXIS/spikes/s4_dt_build
S=$B/src/src
INC="-I$B/build/bin -I$S -I$S/external/LuaAutoC -I$S/external/whereami/src -I$S/external/LibRaw -isystem $S/external -isystem $S/external/OpenCL"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null || true)"
INC="$INC -isystem /ucrt64/include/GraphicsMagick"
gcc -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 \
  -DGDK_DISABLE_DEPRECATED -DSQLITE_CORE -DHAVE_LIBRAW=1 -DHAVE_IMATH -DHAVE_ISO_CODES \
  -O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations \
  -std=c99 -fopenmp \
  $INC c/p448_xcheck.c -o bin/p448_xcheck.exe \
  -L$B/build/bin -ldarktable -llcms2 \
  $(pkg-config --libs glib-2.0 gobject-2.0 gmodule-2.0 2>/dev/null || true)
ls -l bin/p448_xcheck.exe
