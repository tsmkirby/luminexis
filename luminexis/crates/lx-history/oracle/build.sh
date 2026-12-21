#!/usr/bin/env bash
# Run from the repository root with MSYS2 bash.
set -eu
build=${1:?path to the S4 darktable build parent}
out=${2:?path under target for the oracle}
export PATH="/ucrt64/bin:/usr/bin:$PATH"
mkdir -p "$out/tmp"
TMP=$(cygpath -am "$out/tmp")
export TMP TEMP="$TMP" TMPDIR="$TMP"
s="$build/src/src"
gcc -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES \
  -D__USE_MINGW_ANSI_STDIO=1 -DGDK_DISABLE_DEPRECATED -std=gnu99 -O2 -fopenmp \
  -I"$build/build/bin" -I"$s" -I"$s/external/LuaAutoC" -I"$s/external/whereami/src" \
  -isystem "$s/external" -isystem "$s/external/OpenCL" -isystem /ucrt64/include/GraphicsMagick \
  $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw) \
  luminexis/crates/lx-history/oracle/capture.c -o "$out/history-oracle.exe" \
  -L"$build/build/bin" -ldarktable -lsqlite3 $(pkg-config --libs glib-2.0 gobject-2.0)
