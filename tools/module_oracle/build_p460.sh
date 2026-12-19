#!/usr/bin/env bash
# Verify the piece ABI against the source, then build an isolated bridge DLL.
set -eu
cd "$(dirname "$0")"
export PATH="/ucrt64/bin:/usr/bin:$PATH"
python c/p460_check_layout.py
B=../../spikes/s4_dt_build
S=$B/src/src
gcc -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES \
  -D__USE_MINGW_ANSI_STDIO=1 -DGDK_DISABLE_DEPRECATED -std=gnu99 -O2 -fopenmp -shared \
  -I"$B/build/bin" -I"$S" -I"$S/external/LuaAutoC" -I"$S/external/whereami/src" \
  -isystem "$S/external" -isystem "$S/external/OpenCL" -isystem /ucrt64/include/GraphicsMagick \
  $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw) \
  c/dtbridge.c -o bin/dtbridge460.dll -L"$B/build/bin" -ldarktable -llcms2 -lsqlite3 \
  $(pkg-config --libs glib-2.0 gobject-2.0 gmodule-2.0)
