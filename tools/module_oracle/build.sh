#!/usr/bin/env bash
# Build the P1-03 dtbridge.dll (S6 shim + indexed-array field patch) against the read-only S4 tree.
set -eu
cd /c/Dev/LUMINEXIS/tools/module_oracle
B=/c/Dev/LUMINEXIS/spikes/s4_dt_build
S=$B/src/src
INC="-I$B/build/bin -I$S -I$S/external/LuaAutoC -I$S/external/whereami/src -isystem $S/external -isystem $S/external/OpenCL -Ic"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null || true)"
INC="$INC -isystem /ucrt64/include/GraphicsMagick"
gcc -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 \
  -DGDK_DISABLE_DEPRECATED -DBTB_BUILD -std=gnu99 -O2 -shared \
  $INC c/dtbridge.c -o bin/dtbridge.dll \
  -L$B/build/bin -L/ucrt64/lib -ldarktable -llcms2 -lsqlite3 \
  $(pkg-config --libs glib-2.0 gobject-2.0 gmodule-2.0)
ls -l bin/dtbridge.dll
